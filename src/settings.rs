//! User settings, stored as JSON in the platform config folder.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::lang::Lang;

/// Where the other side of the call comes from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SystemAudio {
    /// Only the microphone is recorded.
    Off,
    /// Record what the computer plays (Windows, and macOS 14.6+).
    DefaultOutput,
    /// A specific device, by cpal device id: an output to loop back, or an input such as a
    /// "Monitor of ..." source on Linux or a virtual loopback driver on macOS.
    Device(String),
}

/// What to do when an online meeting starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum OnCall {
    Ask,
    Record,
    Nothing,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The language of Hed's own interface.
    pub interface: Lang,
    /// cpal device id of the microphone; `None` uses the default input.
    pub mic_device: Option<String>,
    pub system_audio: SystemAudio,
    pub on_call: OnCall,
    /// Whisper model name, such as `small` or `base.en`.
    pub whisper_model: String,
    /// Spoken language code (`en`, `es`…), `auto`, or candidates such as `he,en`: then each
    /// call is detected as one of them.
    pub language: String,
    /// Transcribe Hebrew with ivrit.ai's Hebrew model when it's downloaded.
    pub hebrew_model: bool,
    /// OpenAI-compatible endpoint (Ollama, LM Studio, llama.cpp server, OpenAI, Groq…).
    pub llm_base_url: String,
    pub llm_model: String,
    pub llm_api_key: String,
    /// Push-to-talk dictation into any app.
    pub dictation_enabled: bool,
    /// Tidy dictated text with the AI model before pasting.
    pub dictation_ai_cleanup: bool,
    /// Where meetings are saved; `None` uses Documents/Hed.
    pub data_dir: Option<PathBuf>,
    /// New meetings are also copied to Google Drive, once an account is connected.
    pub drive_new_meetings: bool,
    /// A Google Cloud "Desktop app" client to use instead of the one built into Hed.
    pub google_client_id: String,
    pub google_client_secret: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            interface: Lang::of_computer(),
            mic_device: None,
            system_audio: if cfg!(any(target_os = "windows", target_os = "macos")) {
                SystemAudio::DefaultOutput
            } else {
                SystemAudio::Off
            },
            on_call: OnCall::Ask,
            whisper_model: "small".into(),
            language: "auto".into(),
            hebrew_model: false,
            llm_base_url: "http://localhost:11434/v1".into(),
            llm_model: "llama3.2".into(),
            llm_api_key: String::new(),
            dictation_enabled: true,
            dictation_ai_cleanup: false,
            data_dir: None,
            drive_new_meetings: true,
            google_client_id: String::new(),
            google_client_secret: String::new(),
        }
    }
}

fn project_dirs() -> Option<directories::ProjectDirs> {
    directories::ProjectDirs::from("app", "Hed", "Hed")
}

/// Folder for settings and downloaded models.
pub fn config_dir() -> PathBuf {
    project_dirs()
        .map(|d| d.config_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from(".hed"))
}

pub fn models_dir() -> PathBuf {
    project_dirs()
        .map(|d| d.data_dir().join("models"))
        .unwrap_or_else(|| PathBuf::from(".hed/models"))
}

impl Settings {
    fn path() -> PathBuf {
        config_dir().join("settings.json")
    }

    pub fn load() -> Self {
        std::fs::read_to_string(Self::path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> anyhow::Result<()> {
        let path = Self::path();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, serde_json::to_string_pretty(self)?)?;
        Ok(())
    }

    /// Folder that holds one sub-folder per meeting.
    pub fn meetings_dir(&self) -> PathBuf {
        if let Some(dir) = &self.data_dir {
            return dir.clone();
        }
        directories::UserDirs::new()
            .map(|u| {
                u.document_dir()
                    .map(|d| d.to_path_buf())
                    .unwrap_or_else(|| u.home_dir().join("Documents"))
                    .join("Hed")
            })
            .unwrap_or_else(|| config_dir().join("meetings"))
    }
}
