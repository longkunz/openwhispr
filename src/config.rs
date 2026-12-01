use std::{fs, io, path::Path};

use global_hotkey::hotkey::HotKey;
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

use crate::protocol::Endpoint;

pub const DEFAULT_ENDPOINT: &str = "https://stt.gehihi.dev/v1";
pub const DEFAULT_HOTKEY: &str = "Ctrl+Shift+Space";

#[derive(Clone, Default, Deserialize, Serialize)]
pub struct Header {
    pub name: String,
    pub value: String,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct Settings {
    pub endpoint: String,
    pub model: String,
    pub headers: Vec<Header>,
    pub microphone: String,
    pub hotkey: String,
    pub hold_to_talk: bool,
    pub streaming: bool,
    pub live_preview: bool,
    pub auto_paste: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            endpoint: DEFAULT_ENDPOINT.into(),
            model: "vietasr".into(),
            headers: Vec::new(),
            microphone: String::new(),
            hotkey: DEFAULT_HOTKEY.into(),
            hold_to_talk: false,
            streaming: false,
            live_preview: true,
            auto_paste: true,
        }
    }
}

impl Settings {
    pub fn path() -> Option<std::path::PathBuf> {
        dirs::config_dir().map(|dir| dir.join("OpenWhispr Rust").join("cai-dat.json"))
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        match fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|_| "Tệp cài đặt không đúng định dạng.".into()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(_) => Err("Không đọc được tệp cài đặt.".into()),
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        self.write(path)
            .map_err(|_| "Không lưu được tệp cài đặt.".into())
    }

    fn write(&self, path: &Path) -> io::Result<()> {
        let dir = path
            .parent()
            .ok_or_else(|| io::Error::other("Thiếu thư mục cài đặt"))?;
        fs::create_dir_all(dir)?;
        let mut file = NamedTempFile::new_in(dir)?;
        serde_json::to_writer_pretty(file.as_file_mut(), self)?;
        file.as_file().sync_all()?;
        file.persist(path)?;
        Ok(())
    }

    pub fn hotkey(&self) -> Result<HotKey, String> {
        self.hotkey
            .trim()
            .parse()
            .map_err(|_| format!("Phím tắt không hợp lệ. Ví dụ {DEFAULT_HOTKEY}."))
    }

    pub fn endpoint(&self) -> Result<Endpoint, String> {
        Endpoint::new(&self.endpoint, &self.model, &self.headers)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_partial_and_replaces_existing_settings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cai-dat.json");
        fs::write(
            &path,
            r#"{"endpoint":"https://may-chu.example/v1","streaming":true}"#,
        )
        .unwrap();

        let mut settings = Settings::load(&path).unwrap();
        assert_eq!(settings.endpoint, "https://may-chu.example/v1");
        assert_eq!(settings.model, "vietasr");
        assert!(settings.streaming);
        assert_eq!(settings.hotkey, DEFAULT_HOTKEY);
        settings.streaming = false;
        settings.save(&path).unwrap();
        assert!(!Settings::load(&path).unwrap().streaming);
    }
}
