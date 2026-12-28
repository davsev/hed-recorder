//! The window: meetings on the left, the open meeting on the right.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::{Color32, RichText};

use crate::audio::{self, DeviceInfo};
use crate::bus::{AppEvent, Bus, DictationState};
use crate::calls::{self, Call};
use crate::dictation;
use crate::drive::{self, Account, Upload};
use crate::llm::{self, LlmConfig};
use crate::models;
use crate::session::{self, Session};
use crate::settings::{OnCall, Settings, SystemAudio};
use crate::store::{self, Meeting, Speaker};
use crate::transcribe::{ModelChoice, Transcriber};

#[derive(PartialEq)]
enum View {
    Home,
    Meeting(String),
    Settings,
}

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    Notes,
    Transcript,
    Ask,
}

/// The small window that shows over other apps when a call starts or ends.
#[derive(PartialEq, Clone, Copy)]
enum Popup {
    /// A call started: record it?
    Ask,
    /// A call is being recorded without asking; shown until this time.
    Started(Instant),
    /// The call ended: stop recording? It stops by itself at this time, if there is one.
    Ended(Option<Instant>),
}

/// How long after a call a recording that started by itself goes on, in case it resumes.
const STOPS_AFTER: Duration = Duration::from_secs(60);

const ACCENT: Color32 = Color32::from_rgb(0x2f, 0x9e, 0x6e);
const RED: Color32 = Color32::from_rgb(0xd6, 0x45, 0x45);
const ME: Color32 = Color32::from_rgb(0x4a, 0x8f, 0xd9);
const THEM: Color32 = Color32::from_rgb(0xc0, 0x84, 0x2c);

const LANGUAGES: &[(&str, &str)] = &[
    ("auto", "Detect automatically"),
    ("he,en", "Hebrew or English (detects each call)"),
    ("en", "English"),
    ("es", "Spanish"),
    ("pt", "Portuguese"),
    ("fr", "French"),
    ("de", "German"),
    ("it", "Italian"),
    ("nl", "Dutch"),
    ("he", "Hebrew"),
    ("ja", "Japanese"),
    ("zh", "Chinese"),
];

pub struct HedApp {
    settings: Settings,
    shared_settings: Arc<Mutex<Settings>>,
    bus: Bus,
    rx: Receiver<AppEvent>,
    transcriber: Transcriber,
    meetings: Vec<Meeting>,
    dirty: HashSet<String>,
    last_save: Instant,
    session: Option<Session>,
    /// The online meeting going on now.
    call: Option<Call>,
    /// The recording is of an online meeting.
    records_call: bool,
    /// The recording started without asking.
    started_itself: bool,
    popup: Option<Popup>,
    calls_note: Option<String>,
    view: View,
    tab: Tab,
    status: String,
    error: Option<String>,
    writing_notes: HashSet<String>,
    asking: HashSet<String>,
    question: String,
    download: Option<(String, u64, Option<u64>)>,
    inputs: Vec<DeviceInfo>,
    outputs: Vec<DeviceInfo>,
    dictation_state: DictationState,
    dictation_history: Vec<String>,
    dictation_note: Option<String>,
    _hotkeys: Option<global_hotkey::GlobalHotKeyManager>,
    confirm_delete: Option<String>,
    show_my_notes: bool,
    edit_notes: bool,
    /// The sidebar shows only this recurring meeting, and new meetings join it.
    series_filter: Option<String>,
    /// The name being typed for a new recurring meeting.
    new_series: Option<String>,
    account: Option<Account>,
    uploads: Sender<Upload>,
    /// Meetings whose copy in Google Drive may be out of date.
    drive_queue: HashSet<String>,
    uploading: Option<String>,
    drive_error: Option<String>,
    /// Uploads wait until then: a pause after the last edit, longer after a failure.
    drive_wait: Instant,
    /// Set while the browser is open for Google sign-in; setting it to true cancels.
    signing_in: Option<Arc<AtomicBool>>,
}

const DRIVE_PAUSE: Duration = Duration::from_secs(10);
const DRIVE_RETRY: Duration = Duration::from_secs(300);

impl HedApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        crate::fonts::install(&cc.egui_ctx);
        let settings = Settings::load();
        let (tx, rx) = channel();
        let bus = Bus::new(tx, cc.egui_ctx.clone());
        let transcriber = Transcriber::start(model_choice(&settings), bus.clone());
        let shared_settings = Arc::new(Mutex::new(settings.clone()));
        let (hotkeys, dictation_note) =
            match dictation::start(shared_settings.clone(), transcriber.clone(), bus.clone()) {
                Ok(m) => (Some(m), None),
                Err(e) => (None, Some(e)),
            };
        calls::watch(shared_settings.clone(), bus.clone());
        let meetings = store::list(&settings.meetings_dir());
        let uploads = drive::start(bus.clone());
        let mut style = (*cc.egui_ctx.global_style()).clone();
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
        cc.egui_ctx.set_global_style(style);
        let first_run = !models::is_downloaded(&settings.whisper_model);
        Self {
            view: if first_run {
                View::Settings
            } else {
                View::Home
            },
            status: if first_run {
                "Welcome! Download a speech model below to get started.".into()
            } else {
                String::new()
            },
            settings,
            shared_settings,
            bus,
            rx,
            transcriber,
            drive_queue: drive_ids(&meetings),
            meetings,
            dirty: HashSet::new(),
            last_save: Instant::now(),
            session: None,
            call: None,
            records_call: false,
            started_itself: false,
            popup: None,
            calls_note: None,
            tab: Tab::Notes,
            error: None,
            writing_notes: HashSet::new(),
            asking: HashSet::new(),
            question: String::new(),
            download: None,
            inputs: audio::input_devices(),
            outputs: audio::output_devices(),
            dictation_state: DictationState::Idle,
            dictation_history: Vec::new(),
            dictation_note,
            _hotkeys: hotkeys,
            confirm_delete: None,
            show_my_notes: false,
            edit_notes: false,
            series_filter: None,
            new_series: None,
            account: Account::load(),
            uploads,
            uploading: None,
            drive_error: None,
            drive_wait: Instant::now(),
            signing_in: None,
        }
    }

    fn root(&self) -> std::path::PathBuf {
        self.settings.meetings_dir()
    }

    fn meeting_mut(&mut self, id: &str) -> Option<&mut Meeting> {
        self.meetings.iter_mut().find(|m| m.id == id)
    }

    fn meeting(&self, id: &str) -> Option<&Meeting> {
        self.meetings.iter().find(|m| m.id == id)
    }

    fn apply_settings(&mut self) {
        if let Err(e) = self.settings.save() {
            self.error = Some(format!("Couldn't save settings: {e}"));
        }
        if let Ok(mut s) = self.shared_settings.lock() {
            *s = self.settings.clone();
        }
        self.transcriber.set_choice(model_choice(&self.settings));
    }

    fn handle_events(&mut self) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                AppEvent::Segment {
                    meeting_id,
                    segment,
                } => {
                    if let Some(m) = self.meeting_mut(&meeting_id) {
                        m.add_segment(segment);
                        self.dirty.insert(meeting_id);
                    }
                }
                AppEvent::Status(s) => self.status = s,
                AppEvent::Error(e) => self.error = Some(e),
                AppEvent::ModelProgress { name, done, total } => {
                    self.download = Some((name, done, total))
                }
                AppEvent::ModelReady(name) => {
                    self.download = None;
                    self.status = format!("The {name} speech model is ready.");
                    self.transcriber.set_choice(model_choice(&self.settings));
                }
                AppEvent::Enhanced { meeting_id, text } => {
                    self.writing_notes.remove(&meeting_id);
                    if let Some(m) = self.meeting_mut(&meeting_id) {
                        m.enhanced = Some(text);
                        self.dirty.insert(meeting_id);
                    }
                    self.status = "Notes written.".into();
                }
                AppEvent::Answer {
                    meeting_id,
                    question,
                    text,
                } => {
                    self.asking.remove(&meeting_id);
                    if let Some(m) = self.meeting_mut(&meeting_id) {
                        m.qa.push((question, text));
                        self.dirty.insert(meeting_id);
                    }
                }
                AppEvent::Call(call) => self.call_changed(call),
                AppEvent::CallsUnavailable(why) => self.calls_note = why,
                AppEvent::Dictation(state) => {
                    if let DictationState::Pasted(text) = &state {
                        self.dictation_history.insert(0, text.clone());
                        self.dictation_history.truncate(20);
                    }
                    if let DictationState::Failed(e) = &state {
                        self.error = Some(format!("Dictation: {e}"));
                    }
                    self.dictation_state = state;
                }
                AppEvent::DriveSignIn(result) => {
                    self.signing_in = None;
                    match result {
                        Ok(email) => {
                            self.account = Account::load();
                            self.drive_error = None;
                            self.drive_wait = Instant::now();
                            self.status = format!("Connected to Google Drive as {email}.");
                        }
                        Err(e) => self.error = Some(format!("Google Drive: {e}")),
                    }
                }
                AppEvent::DriveSaved {
                    meeting_id,
                    hash,
                    link,
                } => {
                    self.uploading = None;
                    self.drive_error = None;
                    if let Some(m) = self.meeting_mut(&meeting_id) {
                        m.drive_hash = Some(hash);
                        m.drive_link = link.or(m.drive_link.take());
                        self.status = format!("Saved \"{}\" to Google Drive.", m.title);
                        self.dirty.insert(meeting_id);
                    }
                }
                AppEvent::DriveFailed {
                    meeting_id,
                    error,
                    signed_out,
                } => {
                    self.uploading = None;
                    self.drive_queue.insert(meeting_id);
                    self.drive_wait = Instant::now() + DRIVE_RETRY;
                    if signed_out {
                        if let Some(account) = self.account.take() {
                            account.sign_out();
                        }
                        self.error = Some(
                            "Google Drive was disconnected. Connect it again in Settings.".into(),
                        );
                    }
                    self.drive_error = Some(error);
                }
            }
        }
    }

    fn call_changed(&mut self, call: Option<Call>) {
        let is_new = self.call.is_none();
        self.call = call;
        let Some(call) = &self.call else {
            self.popup = (self.session.is_some()
                && self.records_call
                && self.settings.on_call != OnCall::Nothing)
                .then(|| Popup::Ended(self.started_itself.then(|| Instant::now() + STOPS_AFTER)));
            return;
        };
        if self.session.is_some() {
            if matches!(self.popup, Some(Popup::Ended(_))) {
                self.popup = None;
            }
            self.link_call();
            return;
        }
        let waiting = is_new || self.popup == Some(Popup::Ask);
        // A browser on an unknown page may not be a meeting, so that always asks.
        if waiting && self.settings.on_call == OnCall::Record && call.certain {
            self.start_meeting();
            if self.session.is_some() {
                self.started_itself = true;
                self.popup = Some(Popup::Started(Instant::now() + Duration::from_secs(8)));
            }
        } else if waiting {
            self.popup = Some(Popup::Ask);
        }
    }

    /// Notes on the meeting being recorded which call it is.
    fn link_call(&mut self) {
        let (Some(call), Some(id)) = (
            self.call.clone(),
            self.session.as_ref().map(|s| s.meeting_id.clone()),
        ) else {
            return;
        };
        // One recording can outlast its call; a second call doesn't rename it.
        if let Some(m) = self.meeting_mut(&id)
            && (m.call_title.is_none() || m.call_app.as_ref() == Some(&call.app))
        {
            m.set_call(
                &call.app,
                call.title.as_deref().or(m.call_title.clone().as_deref()),
            );
            self.dirty.insert(id);
        }
        self.records_call = true;
    }

    fn popup_timers(&mut self) {
        let now = Instant::now();
        match self.popup {
            Some(Popup::Started(until)) if now >= until => self.popup = None,
            Some(Popup::Ended(Some(at))) if now >= at => self.stop_meeting(),
            _ => {}
        }
    }

    fn save_dirty(&mut self, force: bool) {
        if self.dirty.is_empty() || (!force && self.last_save.elapsed() < Duration::from_secs(2)) {
            return;
        }
        let root = self.root();
        for id in std::mem::take(&mut self.dirty) {
            let recording = self.session.as_ref().is_some_and(|s| s.meeting_id == id);
            let Some(m) = self.meeting_mut(&id) else {
                continue;
            };
            let mut error = None;
            if !recording && let Err(e) = m.settle(&root) {
                error = Some(format!("Couldn't move {} to its folder: {e:#}", m.title));
            }
            if let Err(e) = m.save(&root) {
                error = Some(format!("Couldn't save {}: {e:#}", m.title));
            }
            if m.drive {
                self.drive_queue.insert(id);
                self.drive_wait = self.drive_wait.max(Instant::now() + DRIVE_PAUSE);
            }
            if error.is_some() {
                self.error = error;
            }
        }
        self.last_save = Instant::now();
    }

    /// Sends the next out-of-date meeting to Google Drive once its transcript is finished.
    fn upload_next(&mut self) {
        if self.account.is_none() || self.uploading.is_some() || Instant::now() < self.drive_wait {
            return;
        }
        let recording = self.session.as_ref().map(|s| s.meeting_id.clone());
        let transcribing = self.transcriber.pending() > 0;
        let ready = self.drive_queue.iter().find(|id| {
            !transcribing && recording.as_ref() != Some(*id) && !self.writing_notes.contains(*id)
        });
        let Some(id) = ready.cloned() else {
            return;
        };
        self.drive_queue.remove(&id);
        let Some(m) = self.meeting(&id) else {
            return;
        };
        let empty = m.transcript.is_empty() && m.notes.trim().is_empty() && m.enhanced.is_none();
        if !m.drive || empty {
            return;
        }
        let upload = Upload::new(m);
        if m.drive_hash.as_ref() != Some(&upload.hash) && self.uploads.send(upload).is_ok() {
            self.uploading = Some(id);
        }
    }

    fn connect_drive(&mut self) {
        let Some(client) = drive::client(&self.settings) else {
            return;
        };
        let cancel = Arc::new(AtomicBool::new(false));
        self.signing_in = Some(cancel.clone());
        let bus = self.bus.clone();
        std::thread::spawn(move || {
            let result = drive::sign_in(&client, &cancel, open_url);
            bus.send(AppEvent::DriveSignIn(
                result.map(|a| a.email).map_err(|e| format!("{e:#}")),
            ));
        });
    }

    fn choose_data_folder(&mut self) {
        let Some(dir) = rfd::FileDialog::new()
            .set_title("Where should Hed keep your meetings?")
            .set_directory(self.root())
            .pick_folder()
        else {
            return;
        };
        self.use_data_folder(Some(dir));
    }

    fn use_data_folder(&mut self, dir: Option<std::path::PathBuf>) {
        self.save_dirty(true);
        let old = self.root();
        self.settings.data_dir = dir;
        self.apply_settings();
        if self.root() == old {
            return;
        }
        self.meetings = store::list(&self.root());
        self.drive_queue = drive_ids(&self.meetings);
        self.series_filter = None;
        self.status = format!(
            "Meetings are now saved in {}. Earlier ones are still in {}.",
            self.root().display(),
            old.display()
        );
    }

    /// Writes the shown meetings as two CSV files next to them and opens the folder.
    fn export_csv(&mut self, series: Option<String>) {
        let mut dir = self.root();
        if let Some(s) = &series {
            dir = dir.join(store::folder_name(s));
        }
        let picked: Vec<&Meeting> = self
            .meetings
            .iter()
            .filter(|m| series.is_none() || m.series == series)
            .collect();
        let (list, lines) = store::to_csv(&picked);
        let stamp = chrono::Local::now().format("%Y-%m-%d %H-%M-%S");
        let result = std::fs::create_dir_all(&dir)
            .and_then(|()| std::fs::write(dir.join(format!("Meetings {stamp}.csv")), list))
            .and_then(|()| std::fs::write(dir.join(format!("Transcripts {stamp}.csv")), lines));
        match result {
            Ok(()) => {
                self.status = format!("Exported {} meetings to {}", picked.len(), dir.display());
                open_path(&dir);
            }
            Err(e) => self.error = Some(format!("Couldn't export: {e}")),
        }
    }

    fn start_meeting(&mut self) {
        if self.session.is_some() {
            return;
        }
        let mut meeting = Meeting::new();
        meeting.series = self.series_filter.clone();
        meeting.drive = self.account.is_some() && self.settings.drive_new_meetings;
        let id = meeting.id.clone();
        let dir = meeting.dir(&self.root());
        if !models::is_downloaded(&self.settings.whisper_model) {
            self.error = Some(
                "The speech model isn't downloaded yet, so there will be no live transcript. \
                 The audio is still saved; download the model in Settings and press \"Transcribe again\"."
                    .into(),
            );
        }
        match Session::start(&self.settings, id.clone(), dir, self.transcriber.clone()) {
            Ok((session, warning)) => {
                if let Some(w) = warning {
                    self.error = Some(w);
                }
                self.status = match &session.system_name {
                    Some(s) => format!("Recording {} and {}", session.mic_name, s),
                    None => format!("Recording {}", session.mic_name),
                };
                self.session = Some(session);
                self.meetings.insert(0, meeting);
                self.popup = None;
                self.records_call = false;
                self.started_itself = false;
                self.link_call();
                self.dirty.insert(id.clone());
                self.save_dirty(true);
                self.view = View::Meeting(id);
                self.tab = Tab::Notes;
            }
            Err(e) => self.error = Some(format!("Couldn't start recording: {e:#}")),
        }
    }

    fn stop_meeting(&mut self) {
        if let Some(session) = self.session.take() {
            let id = session.meeting_id.clone();
            let secs = session.elapsed().as_secs();
            session.stop();
            self.popup = None;
            self.status = "Recording stopped. Finishing the transcript…".into();
            let series = self
                .meeting(&id)
                .and_then(|m| store::guess_series(&self.meetings, m));
            if let Some(m) = self.meeting_mut(&id) {
                m.duration_secs = secs;
                if let Some(series) = series {
                    self.status = format!("Recording stopped. Filed under {series}.");
                    self.meeting_mut(&id).unwrap().series = Some(series);
                }
            }
            self.dirty.insert(id);
            self.save_dirty(true);
        }
    }

    fn write_notes(&mut self, id: &str) {
        let Some(m) = self.meeting(id).cloned() else {
            return;
        };
        self.writing_notes.insert(id.to_string());
        let cfg = LlmConfig::from(&self.settings);
        let bus = self.bus.clone();
        std::thread::spawn(move || match llm::enhance(&cfg, &m) {
            Ok(text) => bus.send(AppEvent::Enhanced {
                meeting_id: m.id.clone(),
                text,
            }),
            Err(e) => {
                bus.send(AppEvent::Error(format!("Writing notes failed: {e:#}")));
                bus.send(AppEvent::Enhanced {
                    meeting_id: m.id.clone(),
                    text: m.enhanced.clone().unwrap_or_default(),
                });
            }
        });
    }

    fn ask(&mut self, id: &str) {
        let question = self.question.trim().to_string();
        if question.is_empty() {
            return;
        }
        let Some(m) = self.meeting(id).cloned() else {
            return;
        };
        self.question.clear();
        self.asking.insert(id.to_string());
        let cfg = LlmConfig::from(&self.settings);
        let bus = self.bus.clone();
        std::thread::spawn(move || {
            let text = llm::answer(&cfg, &m, &question).unwrap_or_else(|e| format!("⚠ {e:#}"));
            bus.send(AppEvent::Answer {
                meeting_id: m.id.clone(),
                question,
                text,
            });
        });
    }

    fn retranscribe(&mut self, id: &str) {
        let root = self.root();
        if let Some(m) = self.meeting_mut(id) {
            let dir = m.dir(&root);
            let old = std::mem::take(&mut m.transcript);
            match session::retranscribe(&dir, id, &self.transcriber) {
                Ok(n) => self.status = format!("Transcribing {n} pieces of audio…"),
                Err(e) => {
                    if let Some(m) = self.meeting_mut(id) {
                        m.transcript = old;
                    }
                    self.error = Some(format!("{e:#}"));
                }
            }
            self.dirty.insert(id.to_string());
        }
    }

    fn delete(&mut self, id: &str) {
        let root = self.root();
        let Some(dir) = self.meeting(id).map(|m| m.dir(&root)) else {
            return;
        };
        if let Err(e) = std::fs::remove_dir_all(&dir) {
            self.error = Some(format!("Couldn't delete the meeting: {e}"));
            return;
        }
        self.meetings.retain(|m| m.id != id);
        self.dirty.remove(id);
        self.view = View::Home;
    }

    // ---------- drawing ----------

    /// Shows over other apps, because the call is in front and Hed is behind it.
    fn call_popup(&mut self, ctx: &egui::Context) {
        let Some(popup) = self.popup else {
            return;
        };
        let size = egui::vec2(340.0, 124.0);
        let mut window = egui::ViewportBuilder::default()
            .with_title("Hed")
            .with_inner_size(size)
            .with_resizable(false)
            .with_decorations(false)
            .with_taskbar(false)
            .with_active(false)
            .with_always_on_top();
        if let Some(screen) = ctx.input(|i| i.viewport().monitor_size) {
            window = window.with_position(egui::pos2(screen.x - size.x - 16.0, 44.0));
        }
        let name = match &self.call {
            Some(Call {
                app,
                title: Some(t),
                ..
            }) => format!("{app}: {t}"),
            Some(c) => c.app.clone(),
            None => String::new(),
        };
        let (heading, detail, yes, color, no) = match popup {
            Popup::Ask => {
                let heading = if self.call.as_ref().is_some_and(|c| c.certain) {
                    "Record this meeting?"
                } else {
                    "On a call? Record it?"
                };
                (heading, name, "⏺  Record", ACCENT, "Not now")
            }
            Popup::Started(_) => ("⏺ Recording this meeting", name, "⏹  Stop", RED, "OK"),
            Popup::Ended(at) => {
                let detail = match at {
                    Some(at) => format!(
                        "Recording stops in {} s",
                        at.saturating_duration_since(Instant::now()).as_secs()
                    ),
                    None => "Hed is still recording.".into(),
                };
                (
                    "The call ended. Stop recording?",
                    detail,
                    "⏹  Stop",
                    RED,
                    "Keep recording",
                )
            }
        };
        let mut answer = None;
        ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("call"), window, |ui, _| {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.label(RichText::new(heading).strong().size(15.0));
                let body = egui::TextStyle::Body.resolve(ui.style());
                let detail = crate::bidi::rich(&detail, body, ui.visuals().text_color());
                ui.add(egui::Label::new(detail).truncate());
                if popup == Popup::Ask {
                    ui.label(
                        RichText::new("Tell the others that you're recording.")
                            .small()
                            .weak(),
                    );
                }
                ui.horizontal(|ui| {
                    let text = RichText::new(yes).color(Color32::WHITE);
                    if ui.add(egui::Button::new(text).fill(color)).clicked() {
                        answer = Some(true);
                    }
                    if ui.button(no).clicked() {
                        answer = Some(false);
                    }
                });
            });
        });
        match (answer, popup) {
            (Some(true), Popup::Ask) => self.start_meeting(),
            (Some(true), _) => self.stop_meeting(),
            (Some(false), _) => self.popup = None,
            (None, _) => {}
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(6.0);
        ui.heading(RichText::new("Hed").strong());
        ui.label(
            RichText::new("Free meeting notes, on your computer")
                .small()
                .weak(),
        );
        ui.add_space(4.0);
        if let Some(s) = &self.session {
            let elapsed = s.elapsed().as_secs();
            let label = format!("⏹  Stop  {:02}:{:02}", elapsed / 60, elapsed % 60);
            if ui
                .add_sized(
                    [ui.available_width(), 36.0],
                    egui::Button::new(RichText::new(label).color(Color32::WHITE)).fill(RED),
                )
                .clicked()
            {
                self.stop_meeting();
            }
        } else if ui
            .add_sized(
                [ui.available_width(), 36.0],
                egui::Button::new(RichText::new("⏺  New meeting").color(Color32::WHITE))
                    .fill(ACCENT),
            )
            .on_hover_text("Start recording and taking notes")
            .clicked()
        {
            self.start_meeting();
        }
        self.dictation_badge(ui);
        ui.separator();
        self.series_picker(ui);
        let mut open: Option<String> = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .max_height(ui.available_height() - 44.0)
            .show(ui, |ui| {
                if self.meetings.is_empty() {
                    ui.label(RichText::new("No meetings yet.").weak());
                }
                let mut last_day = String::new();
                for m in &self.meetings {
                    if self.series_filter.is_some() && m.series != self.series_filter {
                        continue;
                    }
                    let day = m.created.format("%A, %b %-d").to_string();
                    if day != last_day {
                        ui.label(RichText::new(&day).small().weak());
                        last_day = day;
                    }
                    let selected = self.view == View::Meeting(m.id.clone());
                    let recording = self.session.as_ref().is_some_and(|s| s.meeting_id == m.id);
                    let title = if recording { format!("⏺ {}", m.title) } else { m.title.clone() };
                    let color = if recording { RED } else { ui.visuals().text_color() };
                    let text = crate::bidi::rich(&title, egui::TextStyle::Button.resolve(ui.style()), color);
                    let r = ui
                        .with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
                            ui.selectable_label(selected, text)
                        })
                        .inner;
                    if r.clicked() {
                        open = Some(m.id.clone());
                    }
                }
            });
        if let Some(id) = open {
            self.view = View::Meeting(id);
            self.question.clear();
            self.new_series = None;
        }
        ui.separator();
        if ui
            .add(egui::Button::selectable(
                self.view == View::Settings,
                "⚙  Settings",
            ))
            .clicked()
        {
            self.view = View::Settings;
            self.inputs = audio::input_devices();
            self.outputs = audio::output_devices();
        }
    }

    /// Narrows the list to one recurring meeting.
    fn series_picker(&mut self, ui: &mut egui::Ui) {
        let names = store::series_names(&self.meetings);
        if self
            .series_filter
            .as_ref()
            .is_some_and(|s| !names.contains(s))
        {
            self.series_filter = None;
        }
        if names.is_empty() {
            return;
        }
        egui::ComboBox::from_id_salt("series filter")
            .selected_text(name_text(
                ui,
                self.series_filter.as_deref().unwrap_or("All meetings"),
            ))
            .width(ui.available_width())
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut self.series_filter, None, "All meetings");
                for name in &names {
                    let text = name_text(ui, name);
                    ui.selectable_value(&mut self.series_filter, Some(name.clone()), text);
                }
            });
        if let Some(series) = self.series_filter.clone() {
            ui.horizontal(|ui| {
                if ui.small_button("Open folder").clicked() {
                    open_path(&self.root().join(store::folder_name(&series)));
                }
                if ui
                    .small_button("Export data")
                    .on_hover_text("Save these meetings as spreadsheets (CSV) in their folder")
                    .clicked()
                {
                    self.export_csv(Some(series));
                }
            });
        }
    }

    /// Which recurring meeting this is, and whether Google Drive has a copy. Returns true
    /// when something changed.
    fn filing_row(&mut self, ui: &mut egui::Ui, idx: usize) -> bool {
        let names = store::series_names(&self.meetings);
        let m = &mut self.meetings[idx];
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            ui.label("Recurring meeting");
            if let Some(name) = &mut self.new_series {
                let mut lay = crate::bidi::layouter(egui::TextStyle::Body.resolve(ui.style()));
                let align = crate::bidi::field_align(name);
                let r = ui.add(
                    egui::TextEdit::singleline(name)
                        .layouter(&mut lay)
                        .align(align)
                        .hint_text("Name, such as Weekly sync")
                        .desired_width(200.0),
                );
                if name.is_empty() && !r.has_focus() && !r.lost_focus() {
                    r.request_focus();
                }
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let typed = name.trim().to_string();
                let add = ui
                    .add_enabled(!typed.is_empty(), egui::Button::new("Add"))
                    .clicked();
                let cancel = ui.button("Cancel").clicked();
                if (add || enter) && !typed.is_empty() {
                    // Names that would share a folder are the same recurring meeting.
                    let folder = store::folder_name(&typed).to_lowercase();
                    let known = names
                        .iter()
                        .find(|n| store::folder_name(n).to_lowercase() == folder);
                    m.series = Some(known.cloned().unwrap_or(typed));
                    changed = true;
                }
                if changed || cancel {
                    self.new_series = None;
                }
            } else {
                egui::ComboBox::from_id_salt("series")
                    .selected_text(name_text(ui, m.series.as_deref().unwrap_or("None")))
                    .show_ui(ui, |ui| {
                        changed |= ui.selectable_value(&mut m.series, None, "None").changed();
                        for name in &names {
                            let text = name_text(ui, name);
                            changed |= ui
                                .selectable_value(&mut m.series, Some(name.clone()), text)
                                .changed();
                        }
                        if ui.selectable_label(false, "New…").clicked() {
                            self.new_series = Some(String::new());
                        }
                    })
                    .response
                    .on_hover_text("Meetings of the same series are kept in their own folder");
            }
            if self.account.is_some() {
                ui.separator();
                changed |= ui
                    .checkbox(&mut m.drive, "Save to Google Drive")
                    .on_hover_text("The notes and transcript, never the audio")
                    .changed();
                if self.uploading.as_ref() == Some(&m.id) {
                    ui.spinner();
                } else if m.drive && self.drive_error.is_some() {
                    ui.label(RichText::new("will try again soon").small().color(RED));
                }
            }
            if let Some(link) = &m.drive_link
                && ui.button("Open in Google Drive").clicked()
            {
                open_url(link);
            }
        });
        changed
    }

    fn dictation_badge(&self, ui: &mut egui::Ui) {
        if !self.settings.dictation_enabled {
            return;
        }
        let (text, color) = match &self.dictation_state {
            DictationState::Listening => ("⏺ Listening… let go to paste".to_string(), RED),
            DictationState::Transcribing => ("… Writing it out".to_string(), THEM),
            _ if self.dictation_note.is_some() => (
                "Dictation unavailable".to_string(),
                ui.visuals().weak_text_color(),
            ),
            _ => (
                format!("Dictate anywhere: hold {}", dictation::SHORTCUT),
                ui.visuals().weak_text_color(),
            ),
        };
        ui.label(RichText::new(text).small().color(color));
    }

    fn home(&mut self, ui: &mut egui::Ui) {
        ui.add_space(60.0);
        ui.vertical_centered(|ui| {
            ui.heading(RichText::new("Your meetings, written down for you").size(26.0));
            ui.add_space(8.0);
            ui.label(
                if self.settings.on_call == OnCall::Nothing || self.calls_note.is_some() {
                    "Press New meeting when a call starts. Type a few notes if you like."
                } else {
                    "Hed notices when a call starts. Press New meeting to record anything else."
                },
            );
            ui.label("Hed transcribes on your computer and turns it all into clear notes.");
            ui.add_space(16.0);
            if self.session.is_none()
                && ui
                    .add_sized(
                        [220.0, 44.0],
                        egui::Button::new(
                            RichText::new("⏺  New meeting")
                                .size(17.0)
                                .color(Color32::WHITE),
                        )
                        .fill(ACCENT),
                    )
                    .clicked()
            {
                self.start_meeting();
            }
            ui.add_space(24.0);
            ui.label(
                RichText::new(format!(
                    "Dictation: hold {} in any app, speak, and let go. Tap it once for hands-free.",
                    dictation::SHORTCUT
                ))
                .weak(),
            );
            if let Some(note) = &self.dictation_note {
                ui.label(RichText::new(note).small().color(RED));
            }
            if !self.dictation_history.is_empty() {
                ui.add_space(10.0);
                ui.label(RichText::new("Recently dictated").strong());
                for t in self.dictation_history.iter().take(5) {
                    ui.horizontal(|ui| {
                        if ui.small_button("Copy").clicked() {
                            ui.ctx().copy_text(t.clone());
                        }
                        let body = egui::TextStyle::Body.resolve(ui.style());
                        ui.label(crate::bidi::line(ui, t, body, ui.visuals().text_color()));
                    });
                }
            }
        });
    }

    fn meeting_view(&mut self, ui: &mut egui::Ui, id: String) {
        let root = self.root();
        let recording = self.session.as_ref().is_some_and(|s| s.meeting_id == id);
        let pending = self.transcriber.pending();
        let writing = self.writing_notes.contains(&id);
        let Some(idx) = self.meetings.iter().position(|m| m.id == id) else {
            self.view = View::Home;
            return;
        };
        let mut changed = false;
        let mut action: Option<&'static str> = None;
        {
            let m = &mut self.meetings[idx];
            let mut heading = crate::bidi::layouter(egui::TextStyle::Heading.resolve(ui.style()));
            let title_align = crate::bidi::field_align(&m.title);
            let title = egui::TextEdit::singleline(&mut m.title)
                .align(title_align)
                .font(egui::TextStyle::Heading)
                .layouter(&mut heading)
                .frame(egui::Frame::NONE)
                .desired_width(f32::INFINITY);
            changed |= ui.add(title).changed();
            ui.label(
                RichText::new(format!(
                    "{} · {}",
                    m.created.format("%A %B %-d, %Y %H:%M"),
                    if recording {
                        "recording".to_string()
                    } else {
                        format!("{} min", m.duration_secs.div_ceil(60))
                    }
                ))
                .weak(),
            );
        }
        if let Some(s) = &self.session
            && recording
        {
            let (mic, sys) = s.levels();
            ui.horizontal(|ui| {
                ui.label(RichText::new("⏺").color(RED));
                level_bar(ui, "You", mic, ME);
                match sys {
                    Some(l) => level_bar(ui, "Others", l, THEM),
                    None => {
                        ui.label(
                            RichText::new("Others: not recorded (see Settings > Computer audio)")
                                .small()
                                .weak(),
                        );
                    }
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            if recording
                && ui
                    .button(RichText::new("⏹ Stop recording").color(RED))
                    .clicked()
            {
                action = Some("stop");
            }
            let can_write = !recording && !writing;
            let label = if writing {
                "✨ Writing notes…"
            } else if self.meetings[idx].enhanced.is_some() {
                "✨ Rewrite notes with AI"
            } else {
                "✨ Write notes with AI"
            };
            if ui
                .add_enabled(can_write, egui::Button::new(label))
                .on_hover_text(format!(
                    "Uses {} at {}",
                    self.settings.llm_model, self.settings.llm_base_url
                ))
                .clicked()
            {
                action = Some("write");
            }
            if writing {
                ui.spinner();
            }
            if ui.button("Copy as Markdown").clicked() {
                ui.ctx().copy_text(self.meetings[idx].to_markdown());
                self.status = "Copied the notes as Markdown.".into();
            }
            if ui.button("Open folder").clicked() {
                open_path(&self.meetings[idx].dir(&root));
            }
            if !recording
                && ui
                    .button("Transcribe again")
                    .on_hover_text("Run the saved audio through the speech model again")
                    .clicked()
            {
                action = Some("retranscribe");
            }
            if !recording {
                if self.confirm_delete.as_deref() == Some(id.as_str()) {
                    if ui
                        .button(RichText::new("Really delete?").color(RED))
                        .clicked()
                    {
                        action = Some("delete");
                    }
                    if ui.button("Keep").clicked() {
                        self.confirm_delete = None;
                    }
                    if self.meetings[idx].drive_link.is_some() {
                        ui.label(RichText::new("The copy in Google Drive stays.").small());
                    }
                } else if ui.button("Delete").clicked() {
                    self.confirm_delete = Some(id.clone());
                }
            }
            if pending > 0 {
                ui.spinner();
                ui.label(
                    RichText::new(format!("{pending} piece(s) of audio left to transcribe"))
                        .small()
                        .weak(),
                );
            }
        });
        changed |= self.filing_row(ui, idx);
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.tab, Tab::Notes, "Notes");
            let n = self.meetings[idx].transcript.len();
            ui.selectable_value(&mut self.tab, Tab::Transcript, format!("Transcript ({n})"));
            ui.selectable_value(&mut self.tab, Tab::Ask, "Ask");
        });
        ui.separator();
        match self.tab {
            Tab::Notes => changed |= self.notes_tab(ui, idx, recording),
            Tab::Transcript => transcript_tab(ui, &self.meetings[idx]),
            Tab::Ask => {
                if self.ask_tab(ui, idx) {
                    action = Some("ask");
                }
            }
        }
        if changed {
            self.dirty.insert(id.clone());
        }
        match action {
            Some("stop") => self.stop_meeting(),
            Some("write") => self.write_notes(&id),
            Some("retranscribe") => self.retranscribe(&id),
            Some("delete") => self.delete(&id),
            Some("ask") => self.ask(&id),
            _ => {}
        }
    }

    fn notes_tab(&mut self, ui: &mut egui::Ui, idx: usize, recording: bool) -> bool {
        let mut changed = false;
        let m = &mut self.meetings[idx];
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if let Some(enhanced) = m.enhanced.as_mut() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("AI notes").small().weak());
                    let label = if self.edit_notes { "Done editing" } else { "Edit" };
                    if ui.small_button(label).clicked() {
                        self.edit_notes = !self.edit_notes;
                    }
                });
                if self.edit_notes {
                    let mut lay = crate::bidi::layouter(egui::TextStyle::Body.resolve(ui.style()));
                    let align = crate::bidi::field_align(enhanced);
                    changed |= ui
                        .add(egui::TextEdit::multiline(enhanced).layouter(&mut lay).align(align).desired_width(f32::INFINITY).desired_rows(18))
                        .changed();
                } else {
                    changed |= crate::markdown::show(ui, enhanced);
                }
                ui.add_space(6.0);
                ui.checkbox(&mut self.show_my_notes, "Show my own notes");
                if !self.show_my_notes {
                    return;
                }
            }
            let hint = if recording {
                "Type notes as you listen: a few words per point is enough. Hed fills in the rest from the transcript."
            } else {
                "Your notes"
            };
            let mut lay = crate::bidi::layouter(egui::TextStyle::Body.resolve(ui.style()));
            let align = crate::bidi::field_align(&m.notes);
            changed |= ui
                .add(egui::TextEdit::multiline(&mut m.notes).layouter(&mut lay).align(align).hint_text(hint).desired_width(f32::INFINITY).desired_rows(16))
                .changed();
        });
        changed
    }

    /// Returns true when the person asked a question.
    fn ask_tab(&mut self, ui: &mut egui::Ui, idx: usize) -> bool {
        let m = &self.meetings[idx];
        let busy = self.asking.contains(&m.id);
        let mut asked = false;
        let mut lay = crate::bidi::layouter(egui::TextStyle::Body.resolve(ui.style()));
        let q_align = crate::bidi::field_align(&self.question);
        ui.horizontal(|ui| {
            let r = ui.add(
                egui::TextEdit::singleline(&mut self.question)
                    .layouter(&mut lay)
                    .align(q_align)
                    .hint_text("Ask about this meeting: \"What did we decide about the budget?\"")
                    .desired_width(ui.available_width() - 80.0),
            );
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (ui.add_enabled(!busy, egui::Button::new("Ask")).clicked() || enter) && !busy {
                asked = true;
            }
            if busy {
                ui.spinner();
            }
        });
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let body = egui::TextStyle::Body.resolve(ui.style());
                for (q, a) in m.qa.iter().rev() {
                    crate::bidi::label(ui, q, body.clone(), ui.visuals().strong_text_color());
                    crate::bidi::label(ui, a, body.clone(), ui.visuals().text_color());
                    ui.separator();
                }
            });
        asked
    }

    fn settings_view(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.heading("Settings");
            ui.add_space(6.0);

            section(ui, "Microphone", |ui| {
                let current = self.settings.mic_device.clone();
                let name = current
                    .as_ref()
                    .and_then(|id| self.inputs.iter().find(|d| &d.id == id).map(|d| d.name.clone()))
                    .unwrap_or_else(|| "Default microphone".into());
                egui::ComboBox::from_id_salt("mic").selected_text(name).width(380.0).show_ui(ui, |ui| {
                    changed |= ui.selectable_value(&mut self.settings.mic_device, None, "Default microphone").changed();
                    for d in &self.inputs {
                        changed |= ui.selectable_value(&mut self.settings.mic_device, Some(d.id.clone()), &d.name).changed();
                    }
                });
            });

            section(ui, "Computer audio (the other people on the call)", |ui| {
                let label = match &self.settings.system_audio {
                    SystemAudio::Off => "Off: microphone only".to_string(),
                    SystemAudio::DefaultOutput => "What my computer plays (default output)".to_string(),
                    SystemAudio::Device(id) => self
                        .outputs
                        .iter()
                        .chain(&self.inputs)
                        .find(|d| &d.id == id)
                        .map(|d| d.name.clone())
                        .unwrap_or_else(|| id.clone()),
                };
                egui::ComboBox::from_id_salt("system").selected_text(label).width(380.0).show_ui(ui, |ui| {
                    changed |= ui.selectable_value(&mut self.settings.system_audio, SystemAudio::Off, "Off: microphone only").changed();
                    changed |= ui
                        .selectable_value(&mut self.settings.system_audio, SystemAudio::DefaultOutput, "What my computer plays (default output)")
                        .changed();
                    ui.label(RichText::new("Outputs").small().weak());
                    for d in &self.outputs {
                        changed |= ui.selectable_value(&mut self.settings.system_audio, SystemAudio::Device(d.id.clone()), &d.name).changed();
                    }
                    ui.label(RichText::new("Inputs (monitor or loopback devices)").small().weak());
                    for d in &self.inputs {
                        changed |= ui
                            .selectable_value(&mut self.settings.system_audio, SystemAudio::Device(d.id.clone()), format!("{} (input)", d.name))
                            .changed();
                    }
                });
                ui.label(RichText::new(SYSTEM_AUDIO_HELP).small().weak());
                if ui.small_button("Refresh devices").clicked() {
                    self.inputs = audio::input_devices();
                    self.outputs = audio::output_devices();
                }
            });

            section(ui, "Online meetings", |ui| {
                let options = [
                    (OnCall::Ask, "Ask me if I want to record"),
                    (OnCall::Record, "Record by itself, and stop after the call"),
                    (OnCall::Nothing, "Do nothing: I press New meeting"),
                ];
                ui.label("When a call starts in Google Meet, Slack, Zoom, Teams or another meeting app:");
                for (value, label) in options {
                    changed |= ui.radio_value(&mut self.settings.on_call, value, label).changed();
                }
                ui.label(RichText::new(CALLS_HELP).small().weak());
                if self.settings.on_call == OnCall::Record {
                    ui.label(RichText::new("In many places everyone on the call has to know, or agree, that it's recorded.").small());
                }
                if let Some(note) = &self.calls_note {
                    ui.label(RichText::new(note).small().color(RED));
                }
            });

            section(ui, "Transcription (runs on this computer)", |ui| {
                egui::ComboBox::from_id_salt("model")
                    .selected_text(self.settings.whisper_model.clone())
                    .width(380.0)
                    .show_ui(ui, |ui| {
                        for (name, size, about) in models::MODELS {
                            let mark = if models::is_downloaded(name) { "✔ " } else { "" };
                            changed |= ui
                                .selectable_value(&mut self.settings.whisper_model, name.to_string(), format!("{mark}{name}  ({size}, {about})"))
                                .changed();
                        }
                    });
                let name = self.settings.whisper_model.clone();
                if let Some((dl, done, total)) = &self.download {
                    let frac = total.map(|t| *done as f32 / t.max(1) as f32).unwrap_or(0.0);
                    ui.add(egui::ProgressBar::new(frac).text(format!("Downloading {dl}: {} MB", done / 1_000_000)));
                } else if models::is_downloaded(&name) {
                    ui.label(RichText::new(format!("✔ {name} is downloaded")).color(ACCENT));
                } else if ui.button(format!("Download {name}")).clicked() {
                    self.download = Some((name.clone(), 0, None));
                    models::download(name, self.bus.clone());
                }
                let lang_label = LANGUAGES
                    .iter()
                    .find(|(c, _)| *c == self.settings.language)
                    .map(|(_, l)| l.to_string())
                    .unwrap_or_else(|| self.settings.language.clone());
                ui.horizontal(|ui| {
                    ui.label("Language");
                    egui::ComboBox::from_id_salt("lang").selected_text(lang_label).show_ui(ui, |ui| {
                        for (code, label) in LANGUAGES {
                            changed |= ui.selectable_value(&mut self.settings.language, code.to_string(), *label).changed();
                        }
                    });
                });
                if self.settings.whisper_model.ends_with(".en") && self.settings.language != "en" && self.settings.language != "auto" {
                    ui.label(RichText::new("English-only models can't transcribe other languages.").small().color(RED));
                }
                if self.settings.language.split(',').any(|l| l == "he") {
                    changed |= ui
                        .checkbox(
                            &mut self.settings.hebrew_model,
                            format!("Use ivrit.ai's Hebrew model for Hebrew speech ({}, much better Hebrew)", models::HEBREW_SIZE),
                        )
                        .changed();
                    if self.settings.hebrew_model && !models::is_downloaded(models::HEBREW) {
                        if self.download.is_none() && ui.button("Download the Hebrew model").clicked() {
                            self.download = Some((models::HEBREW.to_string(), 0, None));
                            models::download(models::HEBREW.to_string(), self.bus.clone());
                        }
                    } else if self.settings.hebrew_model {
                        ui.label(RichText::new("✔ Hebrew model is downloaded; English keeps the model above").small().color(ACCENT));
                    }
                }
            });

            section(ui, "AI notes", |ui| {
                ui.label(RichText::new(
                    "Free and private by default: install Ollama (ollama.com), then run `ollama pull llama3.2`. \
                     Any OpenAI-compatible server works too (LM Studio, llama.cpp, Groq, OpenAI…).",
                ).small().weak());
                ui.horizontal(|ui| {
                    for (label, url, model) in [
                        ("Ollama", "http://localhost:11434/v1", "llama3.2"),
                        ("LM Studio", "http://localhost:1234/v1", "local-model"),
                        ("Groq", "https://api.groq.com/openai/v1", "llama-3.3-70b-versatile"),
                        ("OpenAI", "https://api.openai.com/v1", "gpt-4o-mini"),
                    ] {
                        if ui.small_button(label).clicked() {
                            self.settings.llm_base_url = url.into();
                            self.settings.llm_model = model.into();
                            changed = true;
                        }
                    }
                });
                egui::Grid::new("llm").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label("Server address");
                    changed |= ui.add(egui::TextEdit::singleline(&mut self.settings.llm_base_url).desired_width(320.0)).changed();
                    ui.end_row();
                    ui.label("Model");
                    changed |= ui.add(egui::TextEdit::singleline(&mut self.settings.llm_model).desired_width(320.0)).changed();
                    ui.end_row();
                    ui.label("API key (if needed)");
                    changed |= ui
                        .add(egui::TextEdit::singleline(&mut self.settings.llm_api_key).password(true).desired_width(320.0))
                        .changed();
                    ui.end_row();
                });
                if ui.button("Test connection").clicked() {
                    let cfg = LlmConfig::from(&self.settings);
                    let bus = self.bus.clone();
                    self.status = "Testing the AI server…".into();
                    std::thread::spawn(move || match llm::chat(&cfg, "Reply with the single word OK.", "Ping") {
                        Ok(r) => bus.send(AppEvent::Status(format!("The AI server works: \"{}\"", r.chars().take(40).collect::<String>()))),
                        Err(e) => bus.send(AppEvent::Error(format!("{e:#}"))),
                    });
                }
            });

            section(ui, "Dictation", |ui| {
                changed |= ui
                    .checkbox(&mut self.settings.dictation_enabled, format!("Hold {} in any app to dictate", dictation::SHORTCUT))
                    .changed();
                changed |= ui
                    .checkbox(&mut self.settings.dictation_ai_cleanup, "Tidy dictated text with AI (removes \"um\", fixes punctuation)")
                    .changed();
                ui.label(RichText::new(DICTATION_HELP).small().weak());
                if let Some(note) = &self.dictation_note {
                    ui.label(RichText::new(note).small().color(RED));
                }
            });

            section(ui, "Where meetings are saved", |ui| {
                let dir = self.root();
                ui.label(dir.display().to_string());
                // Files being recorded can't change folders.
                let idle = self.session.is_none() && self.transcriber.pending() == 0;
                ui.horizontal(|ui| {
                    if ui.button("Open").clicked() {
                        let _ = std::fs::create_dir_all(&dir);
                        open_path(&dir);
                    }
                    if ui.add_enabled(idle, egui::Button::new("Choose folder…")).clicked() {
                        self.choose_data_folder();
                    }
                    if self.settings.data_dir.is_some()
                        && ui.add_enabled(idle, egui::Button::new("Use Documents/Hed")).clicked()
                    {
                        self.use_data_folder(None);
                    }
                    if ui.button("Export all as spreadsheets").clicked() {
                        self.export_csv(None);
                    }
                });
                ui.label(RichText::new(
                    "Each meeting is a folder with notes.md, meeting.json and its audio. Recurring meetings \
                     share a folder. If iCloud, OneDrive or Dropbox syncs the folder you choose, they get a copy too.",
                ).small().weak());
            });

            section(ui, "Google Drive (optional)", |ui| changed |= self.drive_settings(ui));
        });
        if changed {
            self.apply_settings();
        }
    }

    fn drive_settings(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        if let Some(account) = &self.account {
            ui.label(RichText::new(format!("✔ Connected as {}", account.email)).color(ACCENT));
            changed |= ui
                .checkbox(
                    &mut self.settings.drive_new_meetings,
                    "Save every new meeting to Google Drive",
                )
                .changed();
            if let Some(e) = self.drive_error.clone() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!("Last upload failed: {e}"))
                            .small()
                            .color(RED),
                    );
                    if ui.small_button("Try again").clicked() {
                        self.drive_error = None;
                        self.drive_queue = drive_ids(&self.meetings);
                        self.drive_wait = Instant::now();
                    }
                });
            }
            if ui.button("Disconnect").clicked()
                && let Some(account) = self.account.take()
            {
                account.sign_out();
                self.drive_error = None;
                self.status = "Google Drive is disconnected. Files already there stay.".into();
            }
        } else if let Some(cancel) = &self.signing_in {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Finish signing in to Google in your browser.");
                if ui.button("Cancel").clicked() {
                    cancel.store(true, Ordering::Relaxed);
                }
            });
        } else {
            let ready = drive::client(&self.settings).is_some();
            if ui
                .add_enabled(ready, egui::Button::new("Connect Google Drive"))
                .clicked()
            {
                self.connect_drive();
            }
            if !ready {
                ui.label("Optional. This copy of Hed has no Google sign-in built in, so it needs your own Google Cloud client.");
            }
            egui::CollapsingHeader::new("Use your own Google Cloud client").show(ui, |ui| {
                egui::Grid::new("google").num_columns(2).show(ui, |ui| {
                    ui.label("Client ID");
                    changed |= ui
                        .add(
                            egui::TextEdit::singleline(&mut self.settings.google_client_id)
                                .desired_width(320.0),
                        )
                        .changed();
                    ui.end_row();
                    ui.label("Client secret");
                    changed |= ui
                        .add(
                            egui::TextEdit::singleline(&mut self.settings.google_client_secret)
                                .password(true)
                                .desired_width(320.0),
                        )
                        .changed();
                    ui.end_row();
                });
                if ui.link("How to create one").clicked() {
                    open_url(DRIVE_GUIDE);
                }
            });
        }
        ui.label(RichText::new(DRIVE_HELP).small().weak());
        changed
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if let Some(e) = self.error.clone() {
                ui.label(RichText::new(format!("⚠ {e}")).color(RED));
                if ui.small_button("Dismiss").clicked() {
                    self.error = None;
                }
            } else {
                ui.label(RichText::new(&self.status).weak());
            }
        });
    }
}

const SYSTEM_AUDIO_HELP: &str = if cfg!(target_os = "macos") {
    "macOS 14.6 or newer records what the computer plays; allow \"System Audio Recording\" when asked. \
     On older macOS, install a loopback driver (such as BlackHole) and pick it as an input."
} else if cfg!(target_os = "windows") {
    "Windows records what the computer plays. Headphones give the cleanest transcript."
} else {
    "On Linux pick the \"Monitor of …\" input of your speakers (PulseAudio/PipeWire). If it isn't listed, \
     choose the \"pulse\" or \"default\" input and select the monitor in pavucontrol's Recording tab."
};

const CALLS_HELP: &str = if cfg!(target_os = "macos") {
    "Hed has to be open. It only looks at which app is using the microphone, on this Mac. To also see the \
     meeting's name in a browser, allow Hed in Privacy & Security > Accessibility."
} else if cfg!(target_os = "linux") {
    "Hed has to be open. It only looks at which app is using the microphone, on this computer. In a \
     browser it can't tell which site the call is on, so it asks."
} else {
    "Hed has to be open. It only looks at which app is using the microphone and the title of its window, \
     on this computer."
};
const DRIVE_GUIDE: &str = "https://github.com/davsev/hed-recorder/blob/main/docs/google-drive.md";

const DRIVE_HELP: &str = "Notes and transcripts go straight from this computer to a Hed folder in your own Drive, \
     as Google Docs. The audio stays here. Hed can only see the files it made. If you edit a \
     document in Drive, a later change in Hed replaces your edit.";

const DICTATION_HELP: &str = if cfg!(target_os = "macos") {
    "macOS will ask to allow Hed in Privacy & Security > Accessibility so it can paste for you."
} else if cfg!(target_os = "linux") {
    "Works on X11. On Wayland the global shortcut may not reach Hed."
} else {
    "The text is pasted where your cursor is; your clipboard is put back afterwards."
};

fn section(ui: &mut egui::Ui, title: &str, body: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(8.0);
    ui.label(RichText::new(title).strong().size(15.0));
    egui::Frame::group(ui.style())
        .inner_margin(10.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            body(ui);
        });
}

fn level_bar(ui: &mut egui::Ui, label: &str, level: f32, color: Color32) {
    ui.label(RichText::new(label).small());
    let (rect, _) = ui.allocate_exact_size(egui::vec2(90.0, 8.0), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 3.0, ui.visuals().extreme_bg_color);
    let frac = (level * 12.0).sqrt().clamp(0.0, 1.0);
    let mut fill = rect;
    fill.set_width(rect.width() * frac);
    painter.rect_filled(fill, 3.0, color);
}

fn transcript_tab(ui: &mut egui::Ui, m: &Meeting) {
    if m.transcript.is_empty() {
        ui.label(
            RichText::new("The transcript appears here a few seconds after people speak.").weak(),
        );
        return;
    }
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .stick_to_bottom(true)
        .show(ui, |ui| {
            let body = egui::TextStyle::Body.resolve(ui.style());
            for s in store::clean_transcript(&m.transcript) {
                let rtl = crate::bidi::has_rtl(&s.text);
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(store::fmt_ms(s.start_ms))
                            .small()
                            .weak()
                            .monospace(),
                    );
                    let color = if s.speaker == Speaker::Me { ME } else { THEM };
                    ui.label(RichText::new(s.speaker.label()).strong().color(color));
                    if !rtl {
                        ui.label(&s.text);
                    }
                });
                if rtl {
                    crate::bidi::label(ui, &s.text, body.clone(), ui.visuals().text_color());
                }
            }
        });
}

fn open_path(path: &std::path::Path) {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(target_os = "windows") {
        "explorer"
    } else {
        "xdg-open"
    };
    let _ = std::process::Command::new(program).arg(path).spawn();
}

fn open_url(url: &str) {
    #[cfg(target_os = "windows")]
    let _ = std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", url])
        .spawn();
    #[cfg(not(target_os = "windows"))]
    open_path(std::path::Path::new(url));
}

/// A meeting series' name on a button or in a list, readable in Hebrew too.
fn name_text(ui: &egui::Ui, name: &str) -> egui::text::LayoutJob {
    let font = egui::TextStyle::Button.resolve(ui.style());
    crate::bidi::rich(name, font, ui.visuals().text_color())
}

fn drive_ids(meetings: &[Meeting]) -> HashSet<String> {
    meetings
        .iter()
        .filter(|m| m.drive)
        .map(|m| m.id.clone())
        .collect()
}

fn model_choice(settings: &Settings) -> ModelChoice {
    ModelChoice {
        path: models::path(&settings.whisper_model),
        language: settings.language.clone(),
        hebrew_path: (settings.hebrew_model && models::is_downloaded(models::HEBREW))
            .then(|| models::path(models::HEBREW)),
    }
}

impl eframe::App for HedApp {
    // Runs even while the window is hidden behind the call.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let before = self.popup;
        self.handle_events();
        self.popup_timers();
        if self.popup.is_some() && before != self.popup {
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                egui::UserAttentionType::Informational,
            ));
        }
        self.save_dirty(false);
        let busy = self.session.is_some()
            || self.transcriber.pending() > 0
            || self.dictation_state == DictationState::Listening
            || self.download.is_some()
            || self.popup.is_some();
        if busy {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::Panel::left("sidebar")
            .resizable(true)
            .default_size(250.0)
            .show(ui, |ui| self.sidebar(ui));
        egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui));
        egui::CentralPanel::default().show(ui, |ui| {
            ui.set_max_width(ui.available_width().min(900.0));
            match &self.view {
                View::Home => self.home(ui),
                View::Settings => self.settings_view(ui),
                View::Meeting(id) => {
                    let id = id.clone();
                    self.meeting_view(ui, id);
                }
            }
        });
        let ctx = ui.ctx().clone();
        self.call_popup(&ctx);
        self.save_dirty(false);
        self.upload_next();
        if self.account.is_some() && !self.drive_queue.is_empty() {
            ui.ctx().request_repaint_after(Duration::from_secs(1));
        }
        let busy = self.session.is_some()
            || self.transcriber.pending() > 0
            || self.dictation_state == DictationState::Listening
            || self.download.is_some();
        if busy {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.stop_meeting();
        self.save_dirty(true);
    }
}
