use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use futures_util::{SinkExt, StreamExt};
use reqwest::Client;
use serde::Deserialize;
use tokio::{
    net::TcpStream,
    sync::{mpsc, oneshot},
    time::{Instant, timeout, timeout_at},
};
use tokio_tungstenite::tungstenite::{
    Message, client::IntoClientRequest, protocol::WebSocketConfig,
};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

use crate::{
    audio::CAPTURE_ERROR,
    protocol::{self, Endpoint, NET_TIMEOUT, SAMPLE_RATE},
};

const FRAME_BYTES: usize = 1_600; // 50 ms of mono PCM16
const MAX_PENDING_FRAMES: usize = 2 * 1024 * 1024 / FRAME_BYTES;
const MAX_RECORDING_BYTES: usize = SAMPLE_RATE as usize * 2 * 60 * 10;

pub enum Event {
    Partial(String),
    Fallback,
    Complete(Result<String, String>),
}

enum Frame {
    Audio(Vec<u8>),
    Eof,
}

pub async fn transcribe(
    client: Client,
    endpoint: Endpoint,
    streaming: bool,
    audio: mpsc::Receiver<Vec<i16>>,
    stop: oneshot::Receiver<()>,
    failed: Arc<AtomicBool>,
    notify: impl Fn(Event),
) -> Result<String, String> {
    let pcm = if streaming {
        let (frames_tx, frames_rx) = mpsc::channel(MAX_PENDING_FRAMES);
        let (overflow_tx, overflow_rx) = oneshot::channel();
        let (pcm, result) = tokio::try_join!(
            collect(audio, stop, failed, Some((frames_tx, overflow_tx))),
            async {
                let result = tokio::select! {
                    result = stream(&endpoint, frames_rx, NET_TIMEOUT, &notify) => result,
                    Ok(()) = overflow_rx => Err("Máy chủ truyền trực tiếp nhận âm thanh quá chậm."),
                };
                if result.is_err() {
                    notify(Event::Fallback);
                }
                Ok(result)
            },
        )?;
        if let Ok(text) = result {
            return Ok(text);
        }
        pcm
    } else {
        collect(audio, stop, failed, None).await?
    };

    if pcm.is_empty() {
        return Ok(String::new());
    }
    protocol::batch(&client, endpoint, pcm).await
}

async fn collect(
    mut audio: mpsc::Receiver<Vec<i16>>,
    mut stop: oneshot::Receiver<()>,
    failed: Arc<AtomicBool>,
    mut stream: Option<(mpsc::Sender<Frame>, oneshot::Sender<()>)>,
) -> Result<Vec<u8>, String> {
    let mut pcm = Vec::new();
    let mut sent = 0;
    let mut check = tokio::time::interval(Duration::from_millis(100));
    loop {
        let incoming = tokio::select! {
            biased;
            _ = &mut stop => {
                audio.close();
                break;
            }
            _ = check.tick() => {
                if failed.load(Ordering::Relaxed) {
                    return Err(CAPTURE_ERROR.into());
                }
                continue;
            }
            frame = audio.recv() => frame,
        };
        let Some(samples) = incoming else { break };
        retain(&mut pcm, &samples)?;
        while stream.is_some() && pcm.len() - sent >= FRAME_BYTES {
            send(
                &mut stream,
                Frame::Audio(pcm[sent..sent + FRAME_BYTES].to_vec()),
            );
            sent += FRAME_BYTES;
        }
    }
    while let Some(samples) = audio.recv().await {
        retain(&mut pcm, &samples)?;
    }
    if failed.load(Ordering::Relaxed) {
        return Err(CAPTURE_ERROR.into());
    }
    while stream.is_some() && sent < pcm.len() {
        let end = (sent + FRAME_BYTES).min(pcm.len());
        send(&mut stream, Frame::Audio(pcm[sent..end].to_vec()));
        sent = end;
    }
    send(&mut stream, Frame::Eof);
    Ok(pcm)
}

fn retain(pcm: &mut Vec<u8>, samples: &[i16]) -> Result<(), String> {
    if samples.len() > (MAX_RECORDING_BYTES - pcm.len()) / 2 {
        return Err("Bản ghi vượt quá giới hạn 10 phút.".into());
    }
    pcm.extend(samples.iter().flat_map(|sample| sample.to_le_bytes()));
    Ok(())
}

fn send(stream: &mut Option<(mpsc::Sender<Frame>, oneshot::Sender<()>)>, frame: Frame) {
    let Some((tx, _)) = stream else { return };
    match tx.try_send(frame) {
        Ok(()) => {}
        Err(error) => {
            if let Some((_, overflow)) = stream.take()
                && matches!(error, mpsc::error::TrySendError::Full(_))
            {
                let _ = overflow.send(());
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Reply {
    Ready {
        sample_rate: u32,
        encoding: String,
    },
    Partial {
        text: String,
    },
    Final {
        text: String,
    },
    Error,
    #[serde(other)]
    Other,
}

fn reply(
    message: Option<Result<Message, tokio_tungstenite::tungstenite::Error>>,
) -> Result<Reply, &'static str> {
    match message {
        Some(Ok(Message::Text(text))) => {
            let invalid = "Máy chủ gửi thông điệp truyền trực tiếp không hợp lệ.";
            let payload: serde_json::Value = serde_json::from_str(&text).map_err(|_| invalid)?;
            if payload.is_object() && payload.get("type").is_none() {
                return Ok(Reply::Other);
            }
            serde_json::from_value(payload).map_err(|_| invalid)
        }
        Some(Ok(Message::Ping(_) | Message::Pong(_))) => Ok(Reply::Other),
        Some(Ok(Message::Binary(_))) => Err("Máy chủ gửi phản hồi nhị phân không hợp lệ."),
        _ => Err("Máy chủ đã ngắt truyền trực tiếp."),
    }
}

async fn connect_stream(
    endpoint: &Endpoint,
    deadline: Duration,
) -> Result<WebSocketStream<MaybeTlsStream<TcpStream>>, &'static str> {
    let mut request = endpoint
        .stream
        .as_str()
        .into_client_request()
        .map_err(|_| "Không tạo được yêu cầu truyền trực tiếp.")?;
    request.headers_mut().extend(endpoint.headers.clone());
    let config = WebSocketConfig::default()
        .read_buffer_size(16 * 1024)
        .write_buffer_size(0)
        .max_write_buffer_size(2 * 1024 * 1024)
        .max_message_size(Some(256 * 1024))
        .max_frame_size(Some(256 * 1024));

    timeout(deadline, async {
        let (mut socket, _) =
            tokio_tungstenite::connect_async_with_config(request, Some(config), true)
                .await
                .map_err(|_| "Không kết nối được với máy chủ truyền trực tiếp.")?;
        loop {
            match reply(socket.next().await)? {
                Reply::Ready {
                    sample_rate: SAMPLE_RATE,
                    encoding,
                } if encoding == "pcm_s16le" => {
                    return Ok(socket);
                }
                Reply::Other => {}
                _ => return Err("Máy chủ không chấp nhận âm thanh PCM16 ở 16 kHz."),
            }
        }
    })
    .await
    .map_err(|_| "Máy chủ truyền trực tiếp chưa sẵn sàng.")?
}

async fn stream(
    endpoint: &Endpoint,
    mut frames: mpsc::Receiver<Frame>,
    deadline: Duration,
    notify: &impl Fn(Event),
) -> Result<String, &'static str> {
    let mut socket = connect_stream(endpoint, deadline).await?;

    let mut final_deadline = None;
    loop {
        tokio::select! {
            biased;
            received = async {
                if let Some(end) = final_deadline {
                    timeout_at(end, socket.next()).await
                        .map_err(|_| "Máy chủ gửi kết quả cuối quá lâu.")
                } else {
                    Ok(socket.next().await)
                }
            } => match reply(received?)? {
                Reply::Partial { text } => notify(Event::Partial(text)),
                Reply::Final { text } if final_deadline.is_some() => return Ok(text),
                Reply::Error | Reply::Final { .. } => {
                    return Err("Máy chủ truyền trực tiếp trả về lỗi.");
                }
                _ => {}
            },
            input = frames.recv(), if final_deadline.is_none() => {
                let (message, finalizing) = match input {
                    Some(Frame::Audio(bytes)) => (Message::Binary(bytes.into()), false),
                    Some(Frame::Eof) => (Message::Text(r#"{"type":"eof"}"#.into()), true),
                    None => return Err("Phiên truyền trực tiếp đã kết thúc."),
                };
                let end = Instant::now() + deadline;
                timeout_at(end, socket.send(message)).await
                    .map_err(|_| "Máy chủ nhận âm thanh quá chậm.")?
                    .map_err(|_| "Không gửi được âm thanh trực tiếp.")?;
                if finalizing {
                    final_deadline = Some(end);
                }
            }
        }
    }
}

pub async fn check_connection(
    client: &Client,
    endpoint: Endpoint,
    streaming: bool,
) -> Result<String, String> {
    const PROBE_TIMEOUT: Duration = Duration::from_secs(12);
    let http = async {
        timeout(PROBE_TIMEOUT, async {
            match protocol::check_models(client, &endpoint).await {
                Ok(true) => Ok("API HTTP phản hồi và có mô hình đã chọn."),
                Ok(false) => Ok("API HTTP phản hồi. Danh sách chưa có mô hình đã chọn."),
                Err(models_error) => {
                    protocol::batch(client, endpoint.clone(), vec![0; FRAME_BYTES * 4])
                        .await
                        .map(|_| "Máy chủ HTTP đã nhận và xử lý bản ghi thử.")
                        .map_err(|batch_error| format!("{models_error} {batch_error}"))
                }
            }
        })
        .await
        .map_err(|_| "API HTTP phản hồi quá lâu.".to_owned())?
    };
    if !streaming {
        return http.await.map(str::to_owned);
    }
    let (http, socket) = tokio::join!(http, connect_stream(&endpoint, PROBE_TIMEOUT));
    match (http, socket) {
        (Ok(http), Ok(_)) => Ok(format!("{http}\nTruyền trực tiếp VietASR đã sẵn sàng.")),
        (Ok(http), Err(stream)) => Ok(format!("{http}\nTruyền trực tiếp chưa sẵn sàng. {stream}")),
        (Err(http), Ok(_)) => Ok(format!("Truyền trực tiếp VietASR đã sẵn sàng.\n{http}")),
        (Err(http), Err(stream)) => Err(format!("{http}\n{stream}")),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };
    use tokio_tungstenite::{
        accept_hdr_async,
        tungstenite::handshake::server::{Request, Response},
    };

    use super::*;
    use crate::config::Header;

    async fn mock_listener() -> (TcpListener, Endpoint) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = Endpoint::new(
            &format!("http://{}/gateway/v1", listener.local_addr().unwrap()),
            "vietasr",
            &[Header {
                name: "X-API-Key".into(),
                value: "test-secret".into(),
            }],
        )
        .unwrap();
        (listener, endpoint)
    }

    fn sample_audio() -> (
        mpsc::Receiver<Vec<i16>>,
        oneshot::Receiver<()>,
        Arc<AtomicBool>,
    ) {
        let (tx, rx) = mpsc::channel(2);
        tx.try_send(vec![42; 801]).unwrap();
        let (stop, stopped) = oneshot::channel();
        stop.send(()).unwrap();
        (rx, stopped, Arc::new(AtomicBool::new(false)))
    }

    #[expect(
        clippy::result_large_err,
        reason = "Tungstenite's handshake callback fixes its error type"
    )]
    async fn receive_audio(
        listener: &TcpListener,
    ) -> tokio_tungstenite::WebSocketStream<tokio::net::TcpStream> {
        let (connection, _) = listener.accept().await.unwrap();
        let mut socket = accept_hdr_async(connection, |request: &Request, response: Response| {
            assert_eq!(request.headers()["x-api-key"], "test-secret");
            assert_eq!(request.uri().path(), "/gateway/v1/stream");
            assert_eq!(
                request.uri().query(),
                Some("pipeline=stream&sample_rate=16000&encoding=pcm_s16le")
            );
            Ok(response)
        })
        .await
        .unwrap();
        socket
            .send(r#"{"service":"vietasr","version":"0.1.0"}"#.into())
            .await
            .unwrap();
        socket
            .send(r#"{"type":"ready","sample_rate":16000,"encoding":"pcm_s16le"}"#.into())
            .await
            .unwrap();
        for expected in [800, 1] {
            let data = socket.next().await.unwrap().unwrap();
            assert_eq!(data, Message::Binary([42, 0].repeat(expected).into()));
        }
        assert_eq!(
            socket.next().await.unwrap().unwrap(),
            Message::Text(r#"{"type":"eof"}"#.into())
        );
        socket
    }

    fn client() -> Client {
        Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(3))
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap()
    }

    #[tokio::test]
    async fn reports_http_models_even_when_stream_sends_an_invalid_response() {
        timeout(Duration::from_secs(4), async {
            let (models, mut endpoint) = mock_listener().await;
            let (stream, stream_endpoint) = mock_listener().await;
            endpoint.stream = stream_endpoint.stream;
            let http = async {
                let (mut connection, _) = models.accept().await.unwrap();
                let mut request = Vec::new();
                while !request.ends_with(b"\r\n\r\n") {
                    request.push(connection.read_u8().await.unwrap());
                }
                let request = String::from_utf8(request).unwrap().to_lowercase();
                assert!(request.starts_with("get /gateway/v1/models http/1.1"));
                assert!(request.contains("x-api-key: test-secret"));
                let body = r#"{"object":"list","data":[{"id":"vietasr"}]}"#;
                connection
                    .write_all(
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
                            body.len()
                        )
                        .as_bytes(),
                    )
                    .await
                    .unwrap();
            };
            let ws = async {
                let (connection, _) = stream.accept().await.unwrap();
                let mut socket = tokio_tungstenite::accept_async(connection).await.unwrap();
                socket.send("not a VietASR message".into()).await.unwrap();
            };
            let client = client();
            let ((), (), result) =
                tokio::join!(http, ws, check_connection(&client, endpoint, true));
            let message = result.unwrap();
            assert!(message.contains("API HTTP phản hồi và có mô hình đã chọn."));
            assert!(message.contains("Truyền trực tiếp chưa sẵn sàng."));
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn preview_can_be_revised_and_empty_final_does_not_upload() {
        timeout(Duration::from_secs(4), async {
            let (listener, endpoint) = mock_listener().await;
            let backend = async {
                let mut socket = receive_audio(&listener).await;
                for message in [
                    r#"{"type":"partial","text":"Xin chào"}"#,
                    r#"{"type":"partial","text":""}"#,
                    r#"{"type":"final","text":""}"#,
                ] {
                    socket.send(message.into()).await.unwrap();
                }
                assert!(
                    timeout(Duration::from_millis(100), listener.accept())
                        .await
                        .is_err()
                );
            };
            let (audio, stop, failed) = sample_audio();
            let previews = Mutex::new(Vec::new());
            let response =
                transcribe(
                    client(),
                    endpoint,
                    true,
                    audio,
                    stop,
                    failed,
                    |event| match event {
                        Event::Partial(text) => previews.lock().unwrap().push(text),
                        _ => panic!("Unexpected fallback"),
                    },
                );
            let ((), result) = tokio::join!(backend, response);
            assert_eq!(result.unwrap(), "");
            assert_eq!(previews.into_inner().unwrap(), ["Xin chào", ""]);
        })
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn socket_close_uploads_all_audio_with_the_same_headers() {
        timeout(Duration::from_secs(4), async {
            let (listener, endpoint) = mock_listener().await;
            let backend = async {
                let mut socket = receive_audio(&listener).await;
                socket.send(r#"{"type":"partial","text":"Đang nghe"}"#.into()).await.unwrap();
                socket.close(None).await.unwrap();

                let (mut http, _) = listener.accept().await.unwrap();
                let mut request = Vec::new();
                let mut buffer = [0; 4096];
                let body_start = loop {
                    let n = http.read(&mut buffer).await.unwrap();
                    assert!(n > 0);
                    request.extend_from_slice(&buffer[..n]);
                    if let Some(i) = request.windows(4).position(|part| part == b"\r\n\r\n") {
                        break i + 4;
                    }
                };
                let headers = String::from_utf8_lossy(&request[..body_start]).to_lowercase();
                assert!(headers.starts_with("post /gateway/v1/audio/transcriptions http/1.1"));
                assert!(headers.contains("x-api-key: test-secret"));
                let size: usize = headers.lines().find_map(|line| line.strip_prefix("content-length: "))
                    .unwrap().parse().unwrap();
                while request.len() < body_start + size {
                    let n = http.read(&mut buffer).await.unwrap();
                    assert!(n > 0);
                    request.extend_from_slice(&buffer[..n]);
                }
                let body = &request[body_start..];
                let wave = protocol::wav(&[42, 0].repeat(801));
                assert!(body.windows(wave.len()).any(|window| window == wave));
                let fields = String::from_utf8_lossy(body);
                assert!(fields.contains("name=\"language\"\r\n\r\nvi\r\n"));
                assert!(fields.contains("name=\"model\"\r\n\r\nvietasr\r\n"));
                let result = r#"{"text":"Xin chào!"}"#;
                http.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{result}", result.len()).as_bytes()).await.unwrap();
            };
            let (audio, stop, failed) = sample_audio();
            let (notify, events) = std::sync::mpsc::channel();
            let response = transcribe(client(), endpoint, true, audio, stop, failed, |event| {
                notify.send(event).unwrap();
            });
            let ((), result) = tokio::join!(backend, response);
            assert_eq!(result.unwrap(), "Xin chào!");
            assert!(events.try_iter().any(|event| matches!(event, Event::Fallback)));
        }).await.unwrap();
    }
}
