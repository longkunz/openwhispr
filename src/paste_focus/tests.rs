use std::{
    env,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    path::PathBuf,
    process::{Child, Command, Stdio},
    ptr,
};

use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, RECT},
    UI::{
        Input::KeyboardAndMouse::{
            INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEINPUT,
            SendInput,
        },
        WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, EnumWindows, GetWindowRect, GetWindowTextW,
            IsWindowVisible, SW_RESTORE, SetCursorPos, SetForegroundWindow, ShowWindow,
        },
    },
};

use super::*;
use crate::platform::Clipboard;

const TITLE: &str = "OpenWhispr HTML input smoke";
const TEXT: &str = "Bản chép lời tiếng Việt.";

#[test]
fn pastes_into_html_input_focused_after_the_transcript_is_copied() {
    if env::var_os("OPENWHISPR_TEST_BROWSER").is_none() {
        return;
    }
    let profile = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (send, responses) = mpsc::channel();
    thread::spawn(move || serve_fixture(listener, send));

    let _browser = Browser(
        Command::new(browser_path())
            .arg(format!("--user-data-dir={}", profile.path().display()))
            .arg(format!("--app={url}"))
            .args([
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-background-networking",
                "--disable-background-mode",
                "--window-position=20,20",
                "--window-size=800,600",
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    assert_eq!(
        responses.recv_timeout(Duration::from_secs(20)).unwrap(),
        "/loaded"
    );
    let window = wait_for(Duration::from_secs(15), browser_window).expect("browser window visible");
    click(window, 4);
    let mut checker = TextInputChecker::default();
    let mut destination = PasteDestination::default();
    destination.capture(PasteTarget::foreground(), &mut checker);

    let owner = ClipboardOwner::new();
    let mut clipboard = Clipboard::new(owner.0);
    let sequence = clipboard
        .copy(TEXT, None, true)
        .unwrap()
        .clipboard_sequence
        .expect("clipboard owns the transcript");

    click(window, 2);
    let pasted = wait_for(Duration::from_secs(8), || {
        let target = destination.focused(&mut checker)?;
        clipboard.paste_copied(target, sequence).then_some(())
    });
    assert!(
        pasted.is_some(),
        "did not recognize a writable browser input"
    );
    assert_eq!(
        responses.recv_timeout(Duration::from_secs(5)).unwrap(),
        "/pasted"
    );
}

fn browser_path() -> PathBuf {
    ["ProgramFiles", "ProgramFiles(x86)"]
        .into_iter()
        .filter_map(env::var_os)
        .flat_map(|directory| {
            let directory = PathBuf::from(directory);
            [
                directory.join(r"Google\Chrome\Application\chrome.exe"),
                directory.join(r"Microsoft\Edge\Application\msedge.exe"),
            ]
        })
        .find(|path| path.is_file())
        .expect("Chrome or Edge installed on the Windows runner")
}

fn serve_fixture(listener: TcpListener, responses: mpsc::Sender<String>) {
    let html = format!(
        r#"<!doctype html><meta charset="utf-8"><title>{TITLE}</title>
        <input aria-label="Ô nhập" style="position:fixed;left:15%;top:35%;width:70%;height:30%">
        <script>
        const entry = document.querySelector("input");
        entry.oninput = () => fetch(entry.value === "{TEXT}" ? "/pasted" : "/wrong");
        fetch("/loaded");
        </script>"#
    );
    for mut stream in listener.incoming().map_while(Result::ok) {
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let mut line = String::new();
        let headers = (|| {
            let mut reader = BufReader::new(&mut stream);
            reader.read_line(&mut line)?;
            let mut header = String::new();
            while reader.read_line(&mut header)? != 0 && !header.trim().is_empty() {
                header.clear();
            }
            Ok::<(), std::io::Error>(())
        })();
        if headers.is_err() {
            continue;
        }
        match line.split_whitespace().nth(1) {
            Some("/") => {
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}",
                    html.len()
                );
            }
            Some(path @ ("/loaded" | "/pasted" | "/wrong")) => {
                let _ = stream.write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n");
                let _ = responses.send(path.into());
                if path != "/loaded" {
                    return;
                }
            }
            _ => {
                let _ = stream.write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n");
            }
        }
    }
}

fn wait_for<T>(timeout: Duration, mut ready: impl FnMut() -> Option<T>) -> Option<T> {
    let until = Instant::now() + timeout;
    loop {
        if let Some(value) = ready() {
            return Some(value);
        }
        if Instant::now() >= until {
            return None;
        }
        thread::sleep(Duration::from_millis(50));
    }
}

fn browser_window() -> Option<HWND> {
    unsafe extern "system" fn find(hwnd: HWND, output: LPARAM) -> i32 {
        let mut title = [0; 160];
        // SAFETY: The callback runs synchronously during EnumWindows.
        let size = unsafe { GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32) };
        if size > 0
            && unsafe { IsWindowVisible(hwnd) } != 0
            && String::from_utf16_lossy(&title[..size as usize]).contains(TITLE)
        {
            unsafe { *(output as *mut HWND) = hwnd };
            return 0;
        }
        1
    }
    let mut hwnd: HWND = ptr::null_mut();
    // SAFETY: The output handle lives through the synchronous enumeration.
    unsafe { EnumWindows(Some(find), ptr::from_mut(&mut hwnd) as LPARAM) };
    (!hwnd.is_null()).then_some(hwnd)
}

fn click(hwnd: HWND, height_divisor: i32) {
    let input = [MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP].map(|flags| INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dwFlags: flags,
                ..Default::default()
            },
        },
    });
    let mut bounds = RECT::default();
    // SAFETY: The test owns its browser window and the INPUT array.
    unsafe {
        ShowWindow(hwnd, SW_RESTORE);
        SetForegroundWindow(hwnd);
        assert_ne!(GetWindowRect(hwnd, &mut bounds), 0);
        let x = (bounds.left + bounds.right) / 2;
        let y = bounds.top + (bounds.bottom - bounds.top) / height_divisor;
        assert_ne!(SetCursorPos(x, y), 0);
        assert_eq!(SendInput(2, input.as_ptr(), size_of::<INPUT>() as i32), 2);
    }
    thread::sleep(Duration::from_millis(250));
}

struct Browser(Child);

impl Drop for Browser {
    fn drop(&mut self) {
        let _ = Command::new("taskkill")
            .args(["/PID", &self.0.id().to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct ClipboardOwner(HWND);

impl ClipboardOwner {
    fn new() -> Self {
        let class: Vec<_> = "STATIC".encode_utf16().chain([0]).collect();
        // SAFETY: The built-in window class is NUL-terminated.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class.as_ptr(),
                ptr::null(),
                0,
                0,
                0,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
            )
        };
        assert!(!hwnd.is_null());
        Self(hwnd)
    }
}

impl Drop for ClipboardOwner {
    fn drop(&mut self) {
        // SAFETY: The test destroys its own clipboard window on the creating thread.
        unsafe { DestroyWindow(self.0) };
    }
}
