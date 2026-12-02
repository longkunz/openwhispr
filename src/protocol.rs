use std::{net::Ipv4Addr, time::Duration};

use reqwest::{
    Client,
    header::{HeaderMap, HeaderName, HeaderValue},
    multipart::{Form, Part},
};
use serde::Deserialize;
use url::{Host, Url};

use crate::config::Header;

pub const SAMPLE_RATE: u32 = 16_000;
pub const NET_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone)]
pub struct Endpoint {
    pub batch: Url,
    pub models: Url,
    pub stream: Url,
    pub model: String,
    pub headers: HeaderMap,
}

impl Endpoint {
    pub fn new(base: &str, model: &str, headers: &[Header]) -> Result<Self, String> {
        let base = base.trim();
        let mut url = if base.contains("://") {
            Url::parse(base)
        } else {
            Url::parse(&format!("https://{base}"))
        }
        .map_err(|_| "Địa chỉ máy chủ không hợp lệ.")?;
        if url.host().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || !(url.scheme() == "https"
                || (url.scheme() == "http" && url.host().is_some_and(local_host)))
        {
            return Err("Hãy dùng HTTPS hoặc địa chỉ HTTP trong mạng nội bộ.".into());
        }

        url.set_fragment(None);
        let path = url.path().trim_end_matches('/');
        let suffixes = [
            "/audio/transcriptions",
            "/audio/translations",
            "/chat/completions",
            "/responses",
            "/models",
            "/stream",
        ];
        let lowercase = path.to_ascii_lowercase();
        let prefix = suffixes
            .iter()
            .find(|suffix| lowercase.ends_with(**suffix))
            .map_or(path, |suffix| &path[..path.len() - suffix.len()]);
        let prefix = if prefix.is_empty() { "/v1" } else { prefix };
        let batch_path = format!("{prefix}/audio/transcriptions");
        let stream_path = format!("{prefix}/stream");
        let mut batch = url.clone();
        batch.set_path(&batch_path);
        let mut models = url.clone();
        models.set_path(&format!("{prefix}/models"));

        url.set_path(&stream_path);
        let scheme = if url.scheme() == "https" { "wss" } else { "ws" };
        url.set_scheme(scheme)
            .map_err(|_| "Địa chỉ truyền trực tiếp không hợp lệ.")?;
        let mut pairs = Vec::new();
        for (key, value) in url.query_pairs().into_owned() {
            if key != "modules"
                && !pairs.iter().any(|(seen, _)| {
                    seen == &key && matches!(key.as_str(), "pipeline" | "sample_rate" | "encoding")
                })
            {
                pairs.push((key, value));
            }
        }
        for (key, value) in [
            ("pipeline", "stream"),
            ("sample_rate", "16000"),
            ("encoding", "pcm_s16le"),
        ] {
            if let Some(pair) = pairs.iter_mut().find(|(name, _)| name == key) {
                pair.1 = value.into();
            } else {
                pairs.push((key.into(), value.into()));
            }
        }
        url.query_pairs_mut().clear().extend_pairs(pairs);

        let model = model.trim();
        if model.is_empty() {
            return Err("Hãy nhập tên mô hình nhận dạng.".into());
        }
        Ok(Self {
            batch,
            models,
            stream: url,
            model: model.into(),
            headers: request_headers(headers)?,
        })
    }
}

fn local_host(host: Host<&str>) -> bool {
    match host {
        Host::Domain(name) => {
            name == "localhost" || name.ends_with(".local") || name.ends_with(".ts.net")
        }
        Host::Ipv4(ip) => {
            let [first, second, _, _] = ip.octets();
            ip == Ipv4Addr::UNSPECIFIED
                || ip.is_loopback()
                || ip.is_private()
                || ip.is_link_local()
                || (first == 100 && (64..=127).contains(&second))
        }
        Host::Ipv6(ip) => ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local(),
    }
}

fn request_headers(rows: &[Header]) -> Result<HeaderMap, String> {
    let mut headers = HeaderMap::new();
    for (index, row) in rows.iter().enumerate() {
        let raw_name = row.name.trim();
        if raw_name.is_empty() && row.value.is_empty() {
            continue;
        }
        let invalid = || format!("Tiêu đề HTTP ở dòng {} không hợp lệ.", index + 1);
        let name = HeaderName::from_bytes(raw_name.as_bytes()).map_err(|_| invalid())?;
        if name.as_str().starts_with("sec-websocket-")
            || matches!(
                name.as_str(),
                "content-type"
                    | "content-length"
                    | "host"
                    | "transfer-encoding"
                    | "connection"
                    | "upgrade"
                    | "trailer"
                    | "te"
                    | "proxy-authorization"
                    | "proxy-authenticate"
            )
        {
            return Err(invalid());
        }
        let mut value = HeaderValue::from_str(row.value.trim()).map_err(|_| invalid())?;
        value.set_sensitive(true);
        headers.insert(name, value);
    }
    Ok(headers)
}

pub fn wav(pcm: &[u8]) -> Vec<u8> {
    let size = pcm.len() as u32;
    let mut wav = Vec::with_capacity(44 + pcm.len());
    wav.extend(b"RIFF");
    wav.extend((36 + size).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes()); // PCM
    wav.extend(1u16.to_le_bytes()); // Mono
    wav.extend(SAMPLE_RATE.to_le_bytes());
    wav.extend((2 * SAMPLE_RATE).to_le_bytes());
    wav.extend(2u16.to_le_bytes()); // Bytes mỗi mẫu
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(size.to_le_bytes());
    wav.extend(pcm);
    wav
}

#[derive(Deserialize)]
struct Transcription {
    text: String,
}

pub async fn batch(client: &Client, endpoint: Endpoint, pcm: Vec<u8>) -> Result<String, String> {
    let file = Part::bytes(wav(&pcm))
        .file_name("ghi-am.wav")
        .mime_str("audio/wav")
        .map_err(|_| "Không tạo được tệp âm thanh.")?;
    let form = Form::new()
        .part("file", file)
        .text("language", "vi")
        .text("model", endpoint.model);
    let response = client
        .post(endpoint.batch)
        .headers(endpoint.headers)
        .multipart(form)
        .send()
        .await
        .map_err(|error| {
            if error.is_timeout() {
                "Máy chủ nhận dạng phản hồi quá lâu."
            } else {
                "Không gửi được bản ghi tới máy chủ."
            }
        })?;
    if !response.status().is_success() {
        return Err(format!(
            "Máy chủ từ chối bản ghi (HTTP {}).",
            response.status().as_u16()
        ));
    }
    response
        .json::<Transcription>()
        .await
        .map(|response| response.text)
        .map_err(|_| "Máy chủ trả về kết quả không hợp lệ.".into())
}

pub async fn check_models(client: &Client, endpoint: &Endpoint) -> Result<bool, String> {
    #[derive(Deserialize)]
    struct Model {
        id: String,
    }

    #[derive(Deserialize)]
    struct ModelList {
        data: Vec<Model>,
    }

    let response = client
        .get(endpoint.models.clone())
        .headers(endpoint.headers.clone())
        .send()
        .await
        .map_err(|_| "Không kết nối được với API danh sách mô hình.".to_owned())?;
    if !response.status().is_success() {
        return Err(format!(
            "API danh sách mô hình trả về HTTP {}.",
            response.status().as_u16()
        ));
    }
    let list: ModelList = response
        .json()
        .await
        .map_err(|_| "API trả về danh sách mô hình không hợp lệ.".to_owned())?;
    Ok(list.data.iter().any(|model| model.id == endpoint.model))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn respects_gateway_paths_query_and_local_http_rules() {
        let endpoint = Endpoint::new(
            "https://speech.example/gateway/v1/audio/transcriptions?token=abc&pipeline=other&modules=vad#ignore",
            "vietasr",
            &[],
        ).unwrap();
        assert_eq!(
            endpoint.stream.as_str(),
            "wss://speech.example/gateway/v1/stream?token=abc&pipeline=stream&sample_rate=16000&encoding=pcm_s16le"
        );
        assert_eq!(endpoint.batch.path(), "/gateway/v1/audio/transcriptions");
        for invalid in [
            "http://127.example.com/v1",
            "https://user:pass@speech.example/v1",
            "file:///tmp/v1",
        ] {
            assert!(Endpoint::new(invalid, "vietasr", &[]).is_err());
        }
        for local in [
            "http://127.0.0.1:8000",
            "http://[::1]:8000",
            "http://100.127.1.2/v1",
        ] {
            assert!(Endpoint::new(local, "vietasr", &[]).is_ok());
        }
    }
}
