//! What Hed is doing. The drawing is in `window` (meetings), `settings` and `bar` (the small
//! window over other apps).

mod bar;
mod settings;
mod window;

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::audio::{self, DeviceInfo};
use crate::background::{self, Ask, Tray};
use crate::bus::{AppEvent, Bus, DictationState};
use crate::calls::{self, Call};
use crate::dictation;
use crate::dictionary::{self, Entry};
use crate::drive::{self, Account, Upload};
use crate::lang::{self, t};
use crate::llm::{self, LlmConfig};
use crate::local_ai;
use crate::models;
use crate::session::{self, Session};
use crate::settings::{OnCall, Settings};
use crate::store::{self, Meeting, Segment};
use crate::tr;
use crate::transcribe::{ModelChoice, Transcriber};

#[derive(PartialEq)]
enum View {
    Home,
    Meeting(String),
    Settings,
}

#[derive(PartialEq, Clone, Copy)]
enum Tab {
    /// What the AI wrote.
    Summary,
    Notes,
    Transcript,
    Ask,
}

/// The small window that shows over other apps when a call starts or ends.
#[derive(PartialEq, Clone, Copy)]
enum Popup {
    /// A call started: record it?
    Ask,
    /// A call is being recorded; shown until this time.
    Started(Instant),
    /// The call ended: stop recording? It stops by itself at this time, if there is one.
    Ended(Option<Instant>),
}

/// How long after a call its recording goes on, in case the call resumes. It took a while
/// already to notice that the call ended.
const STOPS_AFTER: Duration = Duration::from_secs(20);

pub struct HedApp {
    settings: Settings,
    shared_settings: Arc<Mutex<Settings>>,
    bus: Bus,
    rx: Receiver<AppEvent>,
    transcriber: Transcriber,
    meetings: Vec<Meeting>,
    dirty: HashSet<String>,
    /// Meetings whose audio is being transcribed, live or again, with the transcript they
    /// had before.
    transcribing: HashMap<String, Vec<Segment>>,
    /// Unfinished transcripts that were already tried again.
    retried: HashSet<String>,
    /// Meetings from before audio was deleted that still have theirs.
    old_audio: Vec<String>,
    confirm_old_audio: bool,
    last_save: Instant,
    session: Option<Session>,
    /// The online meeting going on now.
    call: Option<Call>,
    /// Nothing was decided yet about recording that meeting.
    undecided: bool,
    /// The recording is of an online meeting.
    records_call: bool,
    /// The recording started during a call, so it stops by itself after it.
    stops_with_call: bool,
    /// The recording started without asking.
    started_itself: bool,
    popup: Option<Popup>,
    calls_note: Option<String>,
    /// Hed can read a call's title from its window.
    titles_allowed: bool,
    /// The text being typed for a new kind of call to always record.
    new_rule: String,
    /// The word being added to the dictionary, and how it's heard.
    new_term: String,
    new_heard: String,
    confirm_dictionary: bool,
    /// A word in the open transcript that is wrong, and what was said.
    wrong: String,
    right: String,
    /// Corrections made in a transcript also go into the dictionary.
    remember_fix: bool,
    /// The line of the open transcript being edited.
    edit_line: Option<usize>,
    /// macOS lets Hed read the calendar.
    calendar_allowed: bool,
    /// The menu bar icon; without one, closing the window has to end Hed.
    tray: Option<Tray>,
    /// The window is closed and Hed goes on in the background.
    hidden: bool,
    /// Started in the background: close the window as soon as it exists.
    hide_first: bool,
    quitting: bool,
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
    dictation: dictation::Control,
    dictation_state: DictationState,
    /// When that state began.
    dictation_since: Instant,
    dictation_history: Vec<String>,
    dictation_note: Option<String>,
    _hotkeys: Option<global_hotkey::GlobalHotKeyManager>,
    confirm_delete: Option<String>,
    /// How loud each side was lately, oldest first.
    levels: VecDeque<(f32, Option<f32>)>,
    last_level: Instant,
    bar: bar::Bar,
    /// The open page of the settings.
    section: settings::Section,
    /// The fields for the AI server's address and model are open.
    edit_server: bool,
    sound_test: Option<SoundTest>,
    /// Who the last sound test heard.
    heard: Option<Heard>,
    llm_test: LlmTest,
    ai_download: Option<AiDownload>,
    /// Why the last download of the built-in AI failed.
    ai_error: Option<String>,
    /// Meetings whose summary is written as soon as the built-in AI is downloaded.
    write_after: HashSet<String>,
    /// Why the last try to write a meeting's summary failed.
    summary_errors: HashMap<String, String>,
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

/// Listens to both sides, without recording, to show that they are heard.
struct SoundTest {
    mic: audio::Capture,
    system: Option<audio::Capture>,
    /// Why the computer can't be heard.
    warning: Option<String>,
    since: Instant,
    heard: Heard,
}

#[derive(Clone, Copy)]
struct Heard {
    me: bool,
    /// `None` when the other side isn't recorded.
    them: Option<bool>,
}

/// The microphone isn't left open when someone forgets to stop the test.
const TEST_LENGTH: Duration = Duration::from_secs(30);

/// The built-in AI model being downloaded.
struct AiDownload {
    id: &'static str,
    done: u64,
    cancel: Arc<AtomicBool>,
}

#[derive(PartialEq)]
enum LlmTest {
    No,
    Running,
    Works,
    Failed(String),
}

const DRIVE_PAUSE: Duration = Duration::from_secs(10);
const DRIVE_RETRY: Duration = Duration::from_secs(300);

impl HedApp {
    pub fn new(cc: &eframe::CreationContext<'_>, hidden: bool) -> Self {
        crate::ui::install(&cc.egui_ctx);
        let mut settings = Settings::load();
        if settings.leave_missing_ollama(local_ai::ollama_answers)
            && let Err(e) = settings.save()
        {
            log::warn!("saving settings: {e}");
        }
        lang::set(settings.interface);
        background::start(&cc.egui_ctx);
        background::login::set(settings.open_at_login);
        let (tx, rx) = channel();
        let bus = Bus::new(tx, cc.egui_ctx.clone());
        let transcriber = Transcriber::start(model_choice(&settings), bus.clone());
        let shared_settings = Arc::new(Mutex::new(settings.clone()));
        let dictation = dictation::Control::default();
        let (hotkeys, dictation_note) = match dictation::start(
            shared_settings.clone(),
            transcriber.clone(),
            bus.clone(),
            dictation.clone(),
        ) {
            Ok(m) => (Some(m), None),
            Err(e) => (None, Some(e)),
        };
        calls::watch(shared_settings.clone(), bus.clone());
        #[cfg(target_os = "macos")]
        if settings.use_calendar && calls::calendar::not_asked() {
            // A new version of Hed can lose the permission.
            ask_for_calendar(&bus);
        }
        let meetings = store::list(&settings.meetings_dir());
        let uploads = drive::start(bus.clone());
        let first_run = !models::is_downloaded(&settings.whisper_model);
        let mut app = Self {
            view: if first_run {
                View::Settings
            } else {
                View::Home
            },
            status: if first_run {
                t("Welcome! Download a speech model to get started.", "ברוך בואך! כדי להתחיל, צריך להוריד מודל תמלול.").into()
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
            transcribing: HashMap::new(),
            retried: HashSet::new(),
            old_audio: Vec::new(),
            confirm_old_audio: false,
            last_save: Instant::now(),
            session: None,
            call: None,
            undecided: false,
            records_call: false,
            stops_with_call: false,
            started_itself: false,
            popup: None,
            calls_note: None,
            titles_allowed: true,
            new_rule: String::new(),
            new_term: String::new(),
            new_heard: String::new(),
            confirm_dictionary: false,
            wrong: String::new(),
            right: String::new(),
            remember_fix: true,
            edit_line: None,
            calendar_allowed: calendar_allowed(),
            tray: Tray::new(),
            hidden: false,
            hide_first: hidden,
            quitting: false,
            tab: Tab::Notes,
            error: None,
            writing_notes: HashSet::new(),
            asking: HashSet::new(),
            question: String::new(),
            download: None,
            inputs: audio::input_devices(),
            outputs: audio::output_devices(),
            dictation,
            dictation_state: DictationState::Idle,
            dictation_since: Instant::now(),
            dictation_history: Vec::new(),
            dictation_note,
            _hotkeys: hotkeys,
            confirm_delete: None,
            levels: VecDeque::new(),
            last_level: Instant::now(),
            bar: bar::Bar::default(),
            section: if first_run {
                settings::Section::Transcription
            } else {
                settings::Section::General
            },
            edit_server: false,
            sound_test: None,
            heard: None,
            llm_test: LlmTest::No,
            ai_download: None,
            ai_error: None,
            write_after: HashSet::new(),
            summary_errors: HashMap::new(),
            edit_notes: false,
            series_filter: None,
            new_series: None,
            account: Account::load(),
            uploads,
            uploading: None,
            drive_error: None,
            drive_wait: Instant::now(),
            signing_in: None,
        };
        app.finish_transcripts();
        app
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
            self.error = Some(tr!("Couldn't save settings: {e}", "לא ניתן לשמור את ההגדרות: {e}"));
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
                AppEvent::Transcribed { meeting_id, complete } => {
                    self.transcribed(&meeting_id, complete)
                }
                AppEvent::Status(s) => self.status = s,
                AppEvent::LlmTested(result) => {
                    self.llm_test = match result {
                        Ok(()) => LlmTest::Works,
                        Err(e) => LlmTest::Failed(e),
                    }
                }
                AppEvent::AiProgress { id, done } => {
                    if let Some(d) = self.ai_download.as_mut().filter(|d| d.id == id) {
                        d.done = done;
                    }
                }
                AppEvent::AiReady(result) => {
                    self.ai_download = None;
                    let waiting = std::mem::take(&mut self.write_after);
                    match result {
                        Ok(()) => {
                            self.status =
                                t("The AI is ready.", "ה-AI מוכן.").into();
                            // These summaries were requested for the built-in model.
                            // Do not send them to an external server if the provider was
                            // changed while the model was downloading.
                            if self.settings.built_in_ai().is_some() {
                                for id in waiting {
                                    self.write_notes(&id);
                                }
                            }
                        }
                        Err(e) => self.ai_error = Some(e),
                    }
                }
                AppEvent::Error(e) => self.error = Some(e),
                AppEvent::ModelProgress { name, done, total } => {
                    self.download = Some((name, done, total))
                }
                AppEvent::ModelReady(name) => {
                    self.download = None;
                    self.status = tr!("The {name} speech model is ready.", "מודל התמלול {name} מוכן.");
                    self.transcriber.set_choice(model_choice(&self.settings));
                    self.retried.clear();
                    self.finish_transcripts();
                }
                AppEvent::Enhanced { meeting_id, text } => {
                    self.writing_notes.remove(&meeting_id);
                    // One try: after a failure, the summary tab has the button.
                    let alone = self
                        .meeting_mut(&meeting_id)
                        .is_some_and(|m| std::mem::take(&mut m.summary_due));
                    if alone {
                        self.dirty.insert(meeting_id.clone());
                    }
                    let text = match text {
                        Ok(text) => text,
                        Err(e) => {
                            if self.view == View::Meeting(meeting_id.clone()) {
                                self.tab = Tab::Summary;
                            } else {
                                self.error = Some(e.clone());
                            }
                            self.summary_errors.insert(meeting_id, e);
                            continue;
                        }
                    };
                    if let Some(m) = self.meeting_mut(&meeting_id) {
                        m.enhanced = Some(text);
                        self.status = t("Summary written.", "הסיכום נכתב.").into();
                        // One nobody asked for doesn't interrupt what is on the screen.
                        if !alone && self.view == View::Meeting(meeting_id.clone()) {
                            self.tab = Tab::Summary;
                        }
                        self.dirty.insert(meeting_id);
                    }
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
                AppEvent::CalendarAllowed(allowed) => self.calendar_allowed = allowed,
                AppEvent::TitlesAllowed(allowed) => self.titles_allowed = allowed,
                AppEvent::CallsUnavailable(why) => self.calls_note = why,
                AppEvent::Dictation(state) => {
                    if let DictationState::Pasted(text) = &state {
                        self.dictation_history.insert(0, text.clone());
                        self.dictation_history.truncate(20);
                    }
                    if let DictationState::Failed(e) = &state {
                        self.error = Some(tr!("Dictation: {e}", "הכתבה: {e}"));
                    }
                    self.dictation_state = state;
                    self.dictation_since = Instant::now();
                    self.levels.clear();
                }
                AppEvent::DriveSignIn(result) => {
                    self.signing_in = None;
                    match result {
                        Ok(email) => {
                            self.account = Account::load();
                            self.drive_error = None;
                            self.drive_wait = Instant::now();
                            self.status = tr!("Connected to Google Drive as {email}.", "מחובר ל-Google Drive בתור {email}.");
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
                        self.status = tr!("Saved \"{}\" to Google Drive.", "\"{}\" נשמרה ב-Google Drive.", m.title);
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
                            t("Google Drive was disconnected. Connect it again in Settings.", "Google Drive התנתק. אפשר לחבר אותו שוב בהגדרות.").into(),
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
                && (self.settings.on_call != OnCall::Nothing || self.started_itself))
                .then(|| Popup::Ended(self.stops_with_call.then(|| Instant::now() + STOPS_AFTER)));
            return;
        };
        self.undecided |= is_new;
        if self.session.is_some() {
            self.undecided = false;
            if matches!(self.popup, Some(Popup::Ended(_))) {
                self.popup = None;
            }
            self.link_call();
            return;
        }
        if !self.undecided {
            return;
        }
        // A browser on an unknown page may not be a meeting, so that always asks.
        let by_itself = (self.settings.on_call == OnCall::Record && call.certain)
            || calls::rules::wanted(&self.settings.record_always, call);
        if by_itself {
            self.undecided = false;
            self.start_meeting();
            if self.session.is_some() {
                self.started_itself = true;
                self.popup = Some(Popup::Started(Instant::now() + Duration::from_secs(8)));
            }
        } else if self.settings.on_call != OnCall::Nothing {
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

    fn close_window(&mut self, ctx: &egui::Context) {
        if self.tray.is_none() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            return;
        }
        self.hidden = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        background::show_in_dock(false);
    }

    fn show_window(&mut self, ctx: &egui::Context) {
        if std::mem::take(&mut self.hidden) {
            background::show_in_dock(true);
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    /// Closing, hiding and showing the window, and what the menu bar icon asks for.
    fn run_in_background(&mut self, ctx: &egui::Context) {
        if std::mem::take(&mut self.hide_first) {
            self.close_window(ctx);
        }
        for ask in background::asked() {
            match ask {
                Ask::Show => self.show_window(ctx),
                Ask::Record if self.session.is_some() => self.stop_meeting(),
                Ask::Record => {
                    self.start_meeting();
                    if self.session.is_none() {
                        // The window says why.
                        self.show_window(ctx);
                    }
                }
                Ask::Quit => {
                    self.quitting = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
        let closing = ctx.input(|i| i.viewport().close_requested());
        if closing && !self.quitting && self.settings.keep_running && self.tray.is_some() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.close_window(ctx);
        }
        let recording = self.session.is_some();
        if let Some(tray) = &mut self.tray {
            tray.update(recording);
        }
        if self.bar.shown {
            background::float_over_full_screen();
        }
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
                error = Some(tr!("Couldn't move {} to its folder: {e:#}", "לא ניתן להעביר את {} לתיקייה: {e:#}", m.title));
            }
            if let Err(e) = m.save(&root) {
                error = Some(tr!("Couldn't save {}: {e:#}", "לא ניתן לשמור את {}: {e:#}", m.title));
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
            .set_title(t("Where should Hed keep your meetings?", "איפה לשמור את הפגישות?"))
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
        self.find_old_audio();
        self.finish_transcripts();
        self.status = tr!(
            "Meetings are now saved in {}. Earlier ones are still in {}.",
            "הפגישות נשמרות מעכשיו ב-{}. הקודמות נשארו ב-{}.",
            self.root().display(),
            old.display()
        );
    }

    fn choose_dictionary_file(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .set_title(t("A list of names and terms", "רשימה של שמות ומונחים"))
            .add_filter("CSV", &["csv", "txt", "tsv"])
            .pick_file()
        {
            self.import_dictionary(&path);
        }
    }

    /// Adds a file's terms to the dictionary.
    fn import_dictionary(&mut self, path: &std::path::Path) {
        const MOST: u64 = 2_000_000;
        let bytes = match std::fs::metadata(path).and_then(|m| {
            if m.len() > MOST { Ok(Vec::new()) } else { std::fs::read(path) }
        }) {
            Ok(bytes) => bytes,
            Err(e) => {
                self.error = Some(tr!("Couldn't read the file: {e}", "לא ניתן לקרוא את הקובץ: {e}"));
                return;
            }
        };
        // A spreadsheet or a picture isn't text.
        let entries = if bytes.starts_with(b"PK") { Vec::new() } else { dictionary::parse(&bytes) };
        if entries.is_empty() {
            self.error = Some(
                t(
                    "No words were found in that file. It has to be a CSV or text file with one term on each line.",
                    "לא נמצאו מילים בקובץ. צריך קובץ CSV או טקסט, עם מונח אחד בכל שורה.",
                )
                .into(),
            );
            return;
        }
        let words = &mut self.settings.dictionary;
        let added = entries.into_iter().filter(|e| dictionary::add(words, e.clone())).count();
        self.status = tr!("Words added to the dictionary: {added}", "מילים שנוספו למילון: {added}");
        self.apply_settings();
    }

    /// Puts right a word the person says was heard wrong in this meeting.
    fn fix_word(&mut self, id: &str) {
        let Some(entry) = Entry::new(&self.right, &self.wrong).filter(|e| e.heard.is_some()) else {
            return;
        };
        let places = self.meeting_mut(id).map_or(0, |m| m.correct(&entry));
        if places == 0 {
            self.status = tr!(
                "\"{}\" isn't in this transcript as a whole word.",
                "\"{}\" לא מופיע בתמליל הזה כמילה שלמה.",
                self.wrong.trim()
            );
            return;
        }
        self.status = tr!("Fixed in {places} places.", "תוקן ב-{places} מקומות.");
        self.dirty.insert(id.to_string());
        if self.remember_fix && dictionary::add(&mut self.settings.dictionary, entry) {
            self.apply_settings();
        }
        self.wrong.clear();
        self.right.clear();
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
                self.status = tr!("Exported {} meetings to {}", "יוצאו {} פגישות אל {}", picked.len(), dir.display());
                open_path(&dir);
            }
            Err(e) => self.error = Some(tr!("Couldn't export: {e}", "הייצוא נכשל: {e}")),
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
                t(
                    "The speech model isn't downloaded yet, so there will be no live transcript. The \
                     audio is kept until then: download the model in Settings and Hed writes the transcript.",
                    "מודל התמלול עוד לא הורד, ולכן לא יהיה תמליל בזמן אמת. ההקלטה נשמרת עד אז: \
                     אחרי שהמודל יורד בהגדרות, Hed כותב את התמליל.",
                )
                .into(),
            );
        }
        self.sound_test = None;
        match Session::start(&self.settings, id.clone(), dir, self.transcriber.clone()) {
            Ok((session, warning)) => {
                if let Some(w) = warning {
                    self.error = Some(w);
                }
                self.status = match &session.system_name {
                    Some(s) => tr!("Recording {} and {}", "מקליט את {} ואת {}", session.mic_name, s),
                    None => tr!("Recording {}", "מקליט את {}", session.mic_name),
                };
                self.session = Some(session);
                self.transcribing.insert(id.clone(), Vec::new());
                self.meetings.insert(0, meeting);
                self.popup = None;
                self.levels.clear();
                self.bar.started();
                self.undecided = false;
                self.records_call = false;
                self.started_itself = false;
                self.link_call();
                self.stops_with_call = self.records_call;
                self.dirty.insert(id.clone());
                self.save_dirty(true);
                self.view = View::Meeting(id);
                self.tab = Tab::Notes;
            }
            Err(e) => self.error = Some(tr!("Couldn't start recording: {e:#}", "לא ניתן להתחיל להקליט: {e:#}")),
        }
    }

    fn stop_meeting(&mut self) {
        if let Some(session) = self.session.take() {
            let id = session.meeting_id.clone();
            let secs = session.elapsed().as_secs();
            session.stop();
            self.popup = None;
            self.status = t("Recording stopped. Finishing the transcript…", "ההקלטה נעצרה. משלים את התמליל…").into();
            let series = self
                .meeting(&id)
                .and_then(|m| store::guess_series(&self.meetings, m));
            if let Some(m) = self.meeting_mut(&id) {
                m.duration_secs = secs;
                if let Some(series) = series {
                    self.status = tr!("Recording stopped. Filed under {series}.", "ההקלטה נעצרה ונשמרה תחת {series}.");
                    self.meeting_mut(&id).unwrap().series = Some(series);
                }
            }
            if self.settings.automatic_summary_allowed() {
                if let Some(m) = self.meeting_mut(&id) {
                    m.summary_due = true;
                }
                // It says that the summary is coming, or offers the AI's download.
                if self.view == View::Meeting(id.clone()) {
                    self.tab = Tab::Summary;
                }
            }
            self.dirty.insert(id);
            self.save_dirty(true);
        }
    }

    /// Whether this meeting's summary will be written without anyone asking.
    fn summary_coming(&self, m: &Meeting) -> bool {
        m.summary_due && self.settings.automatic_summary_allowed()
    }

    /// Writes the next summary that is due, one at a time and not while recording, so the
    /// live transcript keeps up. `transcribed`: no audio was waiting before the last events
    /// were handled, so every transcript is whole.
    fn summarise_next(&mut self, transcribed: bool) {
        if !transcribed || self.session.is_some() || !self.writing_notes.is_empty() {
            return;
        }
        // A transcript can also be waiting for a speech model, or have just been started again.
        let Some(m) = self.meetings.iter_mut().find(|m| {
            m.summary_due
                && (m.transcribed || !m.drop_audio)
                && !self.transcribing.contains_key(&m.id)
        }) else {
            return;
        };
        let id = m.id.clone();
        if !m.worth_summary() {
            m.summary_due = false;
            self.dirty.insert(id);
        } else if self.settings.automatic_summary_allowed() && self.missing_ai().is_none() {
            self.write(&id);
        }
    }

    /// Writes the summary because the person asked.
    fn write_notes(&mut self, id: &str) {
        self.summary_errors.remove(id);
        if self.missing_ai().is_some() {
            // The summary tab has the download button.
            self.tab = Tab::Summary;
            if self.ai_download.is_some() {
                self.write_after.insert(id.to_string());
            }
            return;
        }
        if let Some(m) = self.meeting_mut(id) {
            m.summary_due = false;
        }
        self.write(id);
    }

    fn write(&mut self, id: &str) {
        let Some(m) = self.meeting(id).cloned() else {
            return;
        };
        self.summary_errors.remove(id);
        self.writing_notes.insert(id.to_string());
        let cfg = LlmConfig::from(&self.settings);
        let words = self.settings.dictionary.clone();
        let bus = self.bus.clone();
        std::thread::spawn(move || {
            let text = llm::enhance(&cfg, &m, &words).and_then(|text| {
                anyhow::ensure!(
                    !text.trim().is_empty(),
                    t("the AI answered with nothing", "ה-AI ענה בלי שום טקסט")
                );
                Ok(text)
            });
            bus.send(AppEvent::Enhanced {
                meeting_id: m.id,
                text: text.map_err(|e| {
                    tr!("Writing the summary failed: {e:#}", "כתיבת הסיכום נכשלה: {e:#}")
                }),
            });
        });
    }

    /// The built-in AI model, when it's the one in use and isn't downloaded yet.
    fn missing_ai(&self) -> Option<&'static local_ai::Model> {
        self.settings.built_in_ai().filter(|m| !m.is_downloaded())
    }

    /// Switches to the built-in AI and downloads it if needed, then writes this meeting's
    /// summary.
    fn set_up_ai(&mut self, write: Option<&str>) {
        if self.settings.built_in_ai().is_none() {
            self.settings.llm_base_url = local_ai::ADDRESS.into();
            self.settings.set_external_auto_summary_allowed(false);
            self.settings.llm_model = local_ai::Model::for_this_computer().id.into();
            self.llm_test = LlmTest::No;
            self.apply_settings();
        }
        self.ai_error = None;
        if let Some(model) = self.missing_ai()
            && self.ai_download.is_none()
        {
            self.ai_download = Some(AiDownload {
                id: model.id,
                done: 0,
                cancel: model.download(self.bus.clone()),
            });
        }
        if let Some(id) = write {
            self.write_notes(id);
        }
    }

    fn stop_ai_download(&mut self) {
        if let Some(d) = self.ai_download.take() {
            d.cancel.store(true, Ordering::Relaxed);
        }
        self.write_after.clear();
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
        let words = self.settings.dictionary.clone();
        let bus = self.bus.clone();
        std::thread::spawn(move || {
            let text = llm::answer(&cfg, &m, &question, &words).unwrap_or_else(|e| format!("⚠ {e:#}"));
            bus.send(AppEvent::Answer {
                meeting_id: m.id.clone(),
                question,
                text,
            });
        });
    }

    fn retranscribe(&mut self, id: &str) {
        if self.transcribing.contains_key(id) {
            return;
        }
        if !models::is_downloaded(&self.settings.whisper_model) {
            self.error = Some(
                t(
                    "Download a speech model in Settings first.",
                    "קודם צריך להוריד מודל תמלול בהגדרות.",
                )
                .into(),
            );
            return;
        }
        let root = self.root();
        let Some(dir) = self.meeting(id).map(|m| m.dir(&root)) else {
            return;
        };
        match session::retranscribe(&dir, id, &self.transcriber) {
            Ok(n) => {
                self.status = tr!("Transcribing {n} pieces of audio…", "מתמלל {n} קטעי שמע…");
                let auto = self.settings.automatic_summary_allowed();
                if let Some(m) = self.meeting_mut(id) {
                    m.transcribed = false;
                    m.summary_due = auto && m.enhanced.is_none();
                    let old = std::mem::take(&mut m.transcript);
                    self.transcribing.insert(id.to_string(), old);
                    self.edit_line = None;
                }
                self.dirty.insert(id.to_string());
            }
            Err(e) => self.error = Some(format!("{e:#}")),
        }
    }

    /// A meeting's audio is through the speech model: the transcript is saved and the audio
    /// deleted, unless some of it failed.
    fn transcribed(&mut self, id: &str, complete: bool) {
        let before = self.transcribing.remove(id).unwrap_or_default();
        let root = self.root();
        if let Some(m) = self.meeting_mut(id) {
            if !complete {
                // Trying again makes it due again.
                m.summary_due = false;
            }
            if !complete && before.len() > m.transcript.len() {
                m.transcript = before;
            }
            match session::finish(m, &root, complete) {
                Ok(true) => {
                    self.status = t(
                        "Transcript finished. The audio was deleted.",
                        "התמליל מוכן. ההקלטה נמחקה.",
                    )
                    .into()
                }
                Ok(false) if complete => {
                    self.status = t("Transcript up to date", "התמליל מעודכן").into()
                }
                Ok(false) => {}
                Err(e) => {
                    self.error = Some(tr!(
                        "The audio wasn't deleted: {e:#}",
                        "ההקלטה לא נמחקה: {e:#}"
                    ))
                }
            }
            self.dirty.insert(id.to_string());
        }
        self.finish_transcripts();
    }

    /// Transcribes the next meeting whose audio is still waiting for it, because Hed was
    /// closed early or the speech model was missing. One at a time: audio takes much memory.
    fn finish_transcripts(&mut self) {
        if !self.transcribing.is_empty() || !models::is_downloaded(&self.settings.whisper_model) {
            return;
        }
        let root = self.root();
        while let Some(id) = self
            .meetings
            .iter()
            .find(|m| {
                m.drop_audio
                    && !m.transcribed
                    && !self.retried.contains(&m.id)
                    && !session::audio_files(&m.dir(&root)).is_empty()
            })
            .map(|m| m.id.clone())
        {
            self.retried.insert(id.clone());
            self.retranscribe(&id);
            if !self.transcribing.is_empty() {
                return;
            }
        }
    }

    /// Looks for meetings from before audio was deleted that have both audio and a transcript.
    fn find_old_audio(&mut self) {
        let root = self.root();
        self.confirm_old_audio = false;
        self.old_audio = self
            .meetings
            .iter()
            .filter(|m| {
                !m.drop_audio
                    && !m.transcript.is_empty()
                    && !session::audio_files(&m.dir(&root)).is_empty()
            })
            .map(|m| m.id.clone())
            .collect();
    }

    fn delete_old_audio(&mut self) {
        let root = self.root();
        for id in std::mem::take(&mut self.old_audio) {
            // Being transcribed again: its transcript isn't whole now.
            if self.transcribing.contains_key(&id) {
                continue;
            }
            if let Some(m) = self.meeting(&id)
                && let Err(e) = session::delete_audio(&m.dir(&root))
            {
                self.error = Some(tr!("The audio wasn't deleted: {e}", "ההקלטה לא נמחקה: {e}"));
            }
        }
        self.find_old_audio();
    }

    fn delete(&mut self, id: &str) {
        let root = self.root();
        let Some(dir) = self.meeting(id).map(|m| m.dir(&root)) else {
            return;
        };
        if let Err(e) = std::fs::remove_dir_all(&dir) {
            self.error = Some(tr!("Couldn't delete the meeting: {e}", "לא ניתן למחוק את הפגישה: {e}"));
            return;
        }
        self.meetings.retain(|m| m.id != id);
        self.dirty.remove(id);
        self.view = View::Home;
    }

    fn open_meeting(&mut self, id: String) {
        // Without a summary, that tab says why and how to get one.
        let summary = self
            .meeting(&id)
            .is_some_and(|m| m.enhanced.is_some() || !m.transcript.is_empty());
        let recording = self.session.as_ref().is_some_and(|s| s.meeting_id == id);
        self.tab = if summary && !recording { Tab::Summary } else { Tab::Notes };
        self.view = View::Meeting(id);
        self.question.clear();
        self.wrong.clear();
        self.right.clear();
        self.edit_line = None;
        self.new_series = None;
        self.edit_notes = false;
        self.confirm_delete = None;
    }

    fn open_settings(&mut self) {
        self.view = View::Settings;
        self.calendar_allowed = calendar_allowed();
        self.find_old_audio();
        self.heard = None;
        self.refresh_devices();
    }

    fn refresh_devices(&mut self) {
        self.inputs = audio::input_devices();
        self.outputs = audio::output_devices();
    }

    /// Starts listening to the chosen devices, instead of the ones being tested before.
    fn test_sound(&mut self) {
        self.sound_test = None;
        self.heard = None;
        self.levels.clear();
        let mic = match audio::open_mic(self.settings.mic_device.as_deref()) {
            Ok(mic) => mic,
            Err(e) => {
                self.error = Some(format!("{e:#}"));
                return;
            }
        };
        let (system, warning) = match audio::open_system(&self.settings.system_audio) {
            Ok(system) => (system, None),
            Err(e) => (None, Some(format!("{e:#}"))),
        };
        let them = (system.is_some() || warning.is_some()).then_some(false);
        self.sound_test = Some(SoundTest {
            mic,
            system,
            warning,
            since: Instant::now(),
            heard: Heard { me: false, them },
        });
    }

    fn end_sound_test(&mut self) {
        if let Some(test) = self.sound_test.take() {
            self.heard = Some(test.heard);
            self.levels.clear();
        }
    }

    /// The test ends by itself, and as soon as its page isn't open any more.
    fn watch_sound_test(&mut self) {
        let Some(test) = &self.sound_test else { return };
        let open = self.view == View::Settings
            && self.section == settings::Section::Recording
            && !self.hidden
            && self.session.is_none();
        if !open || test.since.elapsed() > TEST_LENGTH {
            self.end_sound_test();
        }
    }

    /// Keeps the last moments' loudness for the sound waves.
    fn sample_levels(&mut self) {
        let loud = |level: f32| (level * 12.0).sqrt().clamp(0.0, 1.0);
        let sample = if self.dictation_state == DictationState::Listening {
            (loud(self.dictation.level()), None)
        } else if let Some(s) = &self.session {
            let (me, them) = s.levels();
            (loud(me), them.map(loud))
        } else if let Some(test) = &mut self.sound_test {
            let (me, them) = (test.mic.listen(), test.system.as_ref().map(|s| s.listen()));
            test.heard.me |= me > audio::SILENCE;
            if them.is_some_and(|level| level > audio::SILENCE) {
                test.heard.them = Some(true);
            }
            (loud(me), them.map(loud))
        } else {
            return;
        };
        if self.last_level.elapsed() < Duration::from_millis(90) {
            return;
        }
        self.last_level = Instant::now();
        self.levels.push_back(sample);
        if self.levels.len() > window::LEVELS {
            self.levels.pop_front();
        }
    }
}

fn calendar_allowed() -> bool {
    #[cfg(target_os = "macos")]
    return calls::calendar::allowed();
    #[cfg(not(target_os = "macos"))]
    false
}

#[cfg(target_os = "macos")]
fn ask_for_calendar(bus: &Bus) {
    let bus = bus.clone();
    calls::calendar::ask(move |allowed| bus.send(AppEvent::CalendarAllowed(allowed)));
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
        dictionary: settings.dictionary.clone(),
    }
}

impl eframe::App for HedApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        crate::ui::BG.to_normalized_gamma_f32()
    }

    // Runs even while the window is minimised or behind the call.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let before = self.popup;
        let transcribed = self.transcriber.pending() == 0;
        self.handle_events();
        self.popup_timers();
        self.run_in_background(ctx);
        self.watch_sound_test();
        self.sample_levels();
        let told = matches!(self.dictation_state, DictationState::Pasted(_) | DictationState::Failed(_));
        if told && self.dictation_since.elapsed() > Duration::from_secs(2) {
            self.dictation_state = DictationState::Idle;
        }
        if self.popup.is_some() && before != self.popup {
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                egui::UserAttentionType::Informational,
            ));
        }
        if self.bar_state(ctx).is_some() && !self.bar.shown {
            // Drawing the small window needs one pass of `ui`; from then on it keeps going.
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
        }
        self.summarise_next(transcribed);
        self.save_dirty(false);
        self.upload_next();
        let busy = self.session.is_some()
            || self.transcriber.pending() > 0
            || self.dictation_state != DictationState::Idle
            || self.download.is_some()
            || self.ai_download.is_some()
            || self.sound_test.is_some()
            || self.popup.is_some();
        // Minimising the window sends no event everywhere, so look now and then.
        ctx.request_repaint_after(Duration::from_millis(if busy { 100 } else { 500 }));
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.window(ui);
        let ctx = ui.ctx().clone();
        self.show_bar(&ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.stop_meeting();
        self.save_dirty(true);
        local_ai::stop();
    }
}
