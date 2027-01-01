//! User settings, stored as JSON in the platform config folder.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::dictionary::Entry;
use crate::lang::Lang;
use crate::local_ai;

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
    /// Calls with one of these in their title or participants are recorded without asking.
    pub record_always: Vec<String>,
    /// Look up a call's title and participants in the Mac's Calendar.
    pub use_calendar: bool,
    /// Open Hed, without its window, when the person signs in to the computer.
    pub open_at_login: bool,
    /// Closing the window leaves Hed in the menu bar.
    pub keep_running: bool,
    /// Whisper model name, such as `small` or `base.en`.
    pub whisper_model: String,
    /// Spoken language code (`en`, `es`…), `auto`, or candidates such as `he,en`: then each
    /// call is detected as one of them.
    pub language: String,
    /// Transcribe Hebrew with ivrit.ai's Hebrew model when it's downloaded.
    pub hebrew_model: bool,
    /// Names and terms to get right, the newest last.
    pub dictionary: Vec<Entry>,
    /// `local_ai::ADDRESS` for the built-in AI, or an OpenAI-compatible endpoint (Ollama,
    /// LM Studio, llama.cpp server, OpenAI, Groq…).
    pub llm_base_url: String,
    pub llm_model: String,
    pub llm_api_key: String,
    /// Hed used to need Ollama; whether settings from then were already looked at.
    pub ollama_checked: bool,
    /// Write the summary when a meeting ends, without being asked.
    pub auto_summary: bool,
    /// Explicit permission for automatic summaries at this external server address.
    /// Missing in older settings: never infer permission from the master switch.
    pub external_auto_summary_endpoint: Option<String>,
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
            record_always: Vec::new(),
            use_calendar: false,
            open_at_login: true,
            keep_running: true,
            whisper_model: "small".into(),
            language: "auto".into(),
            hebrew_model: false,
            dictionary: Vec::new(),
            llm_base_url: local_ai::ADDRESS.into(),
            llm_model: local_ai::Model::for_this_computer().id.into(),
            llm_api_key: String::new(),
            ollama_checked: false,
            auto_summary: true,
            external_auto_summary_endpoint: None,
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

    /// Hed before 0.4 pointed everyone at Ollama. Where it was never set up, use the built-in
    /// AI. Looks once, so choosing Ollama later stays. Returns whether to save.
    pub fn leave_missing_ollama(&mut self, ollama_answers: impl FnOnce() -> bool) -> bool {
        if self.ollama_checked {
            return false;
        }
        self.ollama_checked = true;
        let untouched =
            self.llm_base_url == "http://localhost:11434/v1" && self.llm_model == "llama3.2";
        if untouched && !ollama_answers() {
            self.llm_base_url = local_ai::ADDRESS.into();
            self.set_external_auto_summary_allowed(false);
            self.llm_model = local_ai::Model::for_this_computer().id.into();
        }
        true
    }

    /// The built-in model in use, unless another AI is chosen.
    pub fn built_in_ai(&self) -> Option<&'static local_ai::Model> {
        if self.llm_base_url.trim() != local_ai::ADDRESS {
            return None;
        }
        Some(
            local_ai::Model::find(self.llm_model.trim())
                .unwrap_or_else(local_ai::Model::for_this_computer),
        )
    }

    /// The endpoint must match the address actually used by LlmConfig. Even loopback
    /// servers can proxy requests elsewhere, so only Hed's built-in AI is trusted by default.
    fn external_endpoint(&self) -> Option<&str> {
        let endpoint = self.llm_base_url.trim().trim_end_matches('/');
        (!endpoint.is_empty() && self.built_in_ai().is_none() && endpoint != local_ai::ADDRESS)
            .then_some(endpoint)
    }

    pub fn external_auto_summary_allowed(&self) -> bool {
        self.external_endpoint().is_some_and(|endpoint| {
            self.external_auto_summary_endpoint.as_deref() == Some(endpoint)
        })
    }

    pub fn set_external_auto_summary_allowed(&mut self, allowed: bool) {
        self.external_auto_summary_endpoint = if allowed {
            self.external_endpoint().map(str::to_owned)
        } else {
            None
        };
    }

    /// Gate every unattended summary; manually requested summaries remain available.
    pub fn automatic_summary_allowed(&self) -> bool {
        self.auto_summary
            && (self.built_in_ai().is_some() || self.external_auto_summary_allowed())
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

#[cfg(test)]
mod tests {
    use super::*;

    fn old(model: &str) -> Settings {
        serde_json::from_str(&format!(
            r#"{{"llm_base_url":"http://localhost:11434/v1","llm_model":"{model}"}}"#
        ))
        .unwrap()
    }

    #[test]
    fn older_cloud_settings_never_inherit_automatic_consent() {
        for url in [
            "https://api.openai.com/v1",
            "https://api.groq.com/openai/v1",
            "http://localhost:11434/v1",
            "https://example.invalid/v1",
        ] {
            for master in ["", ",\"auto_summary\":true", ",\"auto_summary\":false"] {
                let s: Settings = serde_json::from_str(&format!(
                    r#"{{"llm_base_url":"{url}"{master}}}"#
                ))
                .unwrap();
                assert!(!s.automatic_summary_allowed());
                assert!(!s.external_auto_summary_allowed());
            }
        }
    }

    #[test]
    fn explicit_external_consent_is_endpoint_scoped_and_revocable() {
        let mut s: Settings = serde_json::from_str(
            r#"{"llm_base_url":"https://example.invalid/v1/", "auto_summary":true}"#
        )
        .unwrap();
        assert!(!s.automatic_summary_allowed());
        s.set_external_auto_summary_allowed(true);
        assert!(s.automatic_summary_allowed());
        let mut s: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert!(s.automatic_summary_allowed());
        s.auto_summary = false;
        assert!(!s.automatic_summary_allowed());
        s.auto_summary = true;
        s.llm_base_url = "https://other.invalid/v1".into();
        assert!(!s.automatic_summary_allowed());
        s.set_external_auto_summary_allowed(true);
        assert!(s.automatic_summary_allowed());
        s.set_external_auto_summary_allowed(false);
        assert!(!s.automatic_summary_allowed());
    }

    #[test]
    fn local_ai_still_summarises_automatically_unless_disabled() {
        let mut s = Settings::default();
        assert!(s.automatic_summary_allowed());
        assert!(!s.external_auto_summary_allowed());
        s.auto_summary = false;
        assert!(!s.automatic_summary_allowed());
    }

    #[test]
    fn only_an_untouched_and_missing_ollama_is_replaced() {
        let mut s = old("llama3.2");
        assert!(s.leave_missing_ollama(|| false));
        assert!(s.built_in_ai().is_some());

        let mut s = old("llama3.2");
        s.leave_missing_ollama(|| true);
        assert!(s.built_in_ai().is_none());
        // Looked at once: Ollama being closed another day changes nothing.
        assert!(!s.leave_missing_ollama(|| false));
        assert!(s.built_in_ai().is_none());

        let mut s = old("qwen2.5:14b");
        s.leave_missing_ollama(|| false);
        assert_eq!(s.llm_model, "qwen2.5:14b");
    }
}
