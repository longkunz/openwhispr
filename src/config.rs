use std::{fs, io, path::Path};

use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

use crate::protocol::Endpoint;

pub const DEFAULT_ENDPOINT: &str = "https://stt.gehihi.dev/v1";
pub const DEFAULT_HOTKEY: &str = "Ctrl+Shift+Space";
const CLIPBOARD_PREFERENCES_VERSION: u8 = 1;

#[derive(Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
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
    pub keep_clipboard: bool,
    #[serde(default)]
    clipboard_preferences_version: u8,
    pub auto_hide: bool,
    pub position: Position,
    pub sound_cues: bool,
    pub pause_media: bool,
    pub start_minimized: bool,
    pub mic_warm_seconds: u16,
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Position {
    Left,
    Center,
    #[default]
    Right,
}

impl Position {
    pub const ALL: [Self; 3] = [Self::Right, Self::Center, Self::Left];

    pub fn label(self) -> &'static str {
        match self {
            Self::Left => "Dưới bên trái",
            Self::Center => "Dưới ở giữa",
            Self::Right => "Dưới bên phải",
        }
    }
}

pub const WARM_CHOICES: [(u16, &str); 4] = [
    (0, "Tắt"),
    (10, "10 giây"),
    (60, "1 phút"),
    (900, "15 phút"),
];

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
            keep_clipboard: true,
            clipboard_preferences_version: CLIPBOARD_PREFERENCES_VERSION,
            auto_hide: false,
            position: Position::Right,
            sound_cues: true,
            pause_media: false,
            start_minimized: false,
            mic_warm_seconds: 0,
        }
    }
}

impl Settings {
    pub fn path() -> Option<std::path::PathBuf> {
        dirs::config_dir().map(|dir| dir.join("OpenWhispr Rust").join("cai-dat.json"))
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        match fs::read(path) {
            Ok(bytes) => {
                let mut settings: Self = serde_json::from_slice(&bytes)
                    .map_err(|_| "Tệp cài đặt không đúng định dạng.")?;
                if settings.clipboard_preferences_version == 0 {
                    // Older installations serialized the old clipboard default as false.
                    if settings.auto_paste {
                        settings.keep_clipboard = true;
                    }
                    settings.clipboard_preferences_version = CLIPBOARD_PREFERENCES_VERSION;
                }
                Ok(settings)
            }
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

    pub fn same_server(&self, other: &Self) -> bool {
        self.endpoint == other.endpoint
            && self.model == other.model
            && self.headers == other.headers
            && self.streaming == other.streaming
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

    #[test]
    fn upgrades_legacy_clipboard_default_and_respects_new_saves() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cai-dat.json");
        fs::write(&path, r#"{"auto_paste":true,"keep_clipboard":false}"#).unwrap();
        let mut settings = Settings::load(&path).unwrap();
        assert!(settings.keep_clipboard);
        settings.keep_clipboard = false;
        settings.save(&path).unwrap();
        assert!(!Settings::load(&path).unwrap().keep_clipboard);

        fs::write(&path, r#"{"auto_paste":false,"keep_clipboard":false}"#).unwrap();
        let settings = Settings::load(&path).unwrap();
        assert!(!settings.auto_paste);
        assert!(!settings.keep_clipboard);
    }
}
