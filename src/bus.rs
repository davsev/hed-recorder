//! Messages from worker threads to the UI.

use std::sync::mpsc::Sender;

use crate::calls::Call;
use crate::store::Segment;

#[derive(Debug)]
pub enum AppEvent {
    /// A piece of transcript for a meeting.
    Segment {
        meeting_id: String,
        segment: Segment,
    },
    /// All of a meeting's audio went through the speech model. `complete` is false when some
    /// of it couldn't be transcribed.
    Transcribed {
        meeting_id: String,
        complete: bool,
    },
    /// Something the person should know, shown in the status bar.
    Status(String),
    Error(String),
    ModelProgress {
        name: String,
        done: u64,
        total: Option<u64>,
    },
    ModelReady(String),
    /// Bytes of the built-in AI model that are here.
    AiProgress {
        id: &'static str,
        done: u64,
    },
    /// The built-in AI model is downloaded, or why it isn't.
    AiReady(Result<(), String>),
    /// The answer to "Test connection".
    LlmTested(Result<(), String>),
    /// AI-written notes for a meeting, or why there are none.
    Enhanced {
        meeting_id: String,
        text: Result<String, String>,
    },
    /// An answer to a question about a meeting.
    Answer {
        meeting_id: String,
        question: String,
        text: String,
    },
    Dictation(DictationState),
    /// An online meeting started or got a better name; `None` when it ended.
    Call(Option<Call>),
    /// Whether macOS lets Hed read the calendar.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    CalendarAllowed(bool),
    /// Whether macOS lets Hed read window titles, where a call's title is.
    TitlesAllowed(bool),
    /// Why meetings can't be noticed on this computer; `None` once they can.
    CallsUnavailable(Option<String>),
    /// Google sign-in finished: the account's address, or why it failed.
    DriveSignIn(Result<String, String>),
    DriveSaved {
        meeting_id: String,
        hash: String,
        link: Option<String>,
    },
    DriveFailed {
        meeting_id: String,
        error: String,
        /// Google no longer accepts the saved sign-in.
        signed_out: bool,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum DictationState {
    Idle,
    Listening,
    Transcribing,
    Pasted(String),
    Failed(String),
}

/// Sends events to the UI and wakes it up.
#[derive(Clone)]
pub struct Bus {
    tx: Sender<AppEvent>,
    ctx: egui::Context,
}

impl Bus {
    pub fn new(tx: Sender<AppEvent>, ctx: egui::Context) -> Self {
        Self { tx, ctx }
    }

    pub fn send(&self, event: AppEvent) {
        let _ = self.tx.send(event);
        self.ctx.request_repaint();
    }
}
