//! The settings page.

use egui::{Margin, Sense, vec2};

use super::window::{page, shortcut_keys};
use super::*;
use crate::bidi;
use crate::lang::Lang;
use crate::settings::SystemAudio;
use crate::ui::{self, Icon, Kind, Weight, font};

/// The pages of the settings.
#[derive(Clone, Copy, PartialEq)]
pub enum Section {
    General,
    Recording,
    Transcription,
    Dictionary,
    Summary,
    Dictation,
    Files,
}

impl Section {
    const ALL: [Section; 7] = [
        Section::General,
        Section::Recording,
        Section::Transcription,
        Section::Dictionary,
        Section::Summary,
        Section::Dictation,
        Section::Files,
    ];

    fn title(self) -> &'static str {
        match self {
            Section::General => t("General", "כללי"),
            Section::Recording => t("Recording", "הקלטה"),
            Section::Transcription => t("Transcription", "תמלול"),
            Section::Dictionary => t("Dictionary", "מילון"),
            Section::Summary => t("Summary", "סיכום"),
            Section::Dictation => t("Dictation", "הכתבה"),
            Section::Files => t("Files", "קבצים"),
        }
    }
}

const LANGUAGES: &[(&str, &str, &str)] = &[
    (
        "he,en",
        "Hebrew or English (detects each call)",
        "עברית או אנגלית (זיהוי בכל שיחה)",
    ),
    ("auto", "Detect automatically", "זיהוי אוטומטי"),
    ("he", "Hebrew", "עברית"),
    ("en", "English", "אנגלית"),
    ("es", "Spanish", "ספרדית"),
    ("pt", "Portuguese", "פורטוגזית"),
    ("fr", "French", "צרפתית"),
    ("de", "German", "גרמנית"),
    ("it", "Italian", "איטלקית"),
    ("nl", "Dutch", "הולנדית"),
    ("ja", "Japanese", "יפנית"),
    ("zh", "Chinese", "סינית"),
];

/// Name, address, model. The built-in AI picks its own model.
const PROVIDERS: &[(&str, &str, &str)] = &[
    ("Hed", local_ai::ADDRESS, ""),
    ("Ollama", "http://localhost:11434/v1", "llama3.2"),
    ("LM Studio", "http://localhost:1234/v1", "local-model"),
    (
        "Groq",
        "https://api.groq.com/openai/v1",
        "llama-3.3-70b-versatile",
    ),
    ("OpenAI", "https://api.openai.com/v1", "gpt-4o-mini"),
];

/// The server in a web address: "api.groq.com".
fn host(url: &str) -> &str {
    let rest = url
        .trim()
        .split_once("://")
        .map_or(url.trim(), |(_, rest)| rest);
    let server = rest.split(['/', '?', '#']).next().unwrap_or("");
    let server = server.rsplit_once('@').map_or(server, |(_, s)| s);
    if server.starts_with('[') {
        return server.split_inclusive(']').next().unwrap_or(server);
    }
    server.split(':').next().unwrap_or(server)
}

fn is_local(url: &str) -> bool {
    url.trim() == local_ai::ADDRESS
        || matches!(
        host(url).to_lowercase().as_str(),
        "localhost" | "127.0.0.1" | "[::1]"
    )
}

/// The AI in use, and whether it runs on this computer.
pub fn provider(settings: &Settings) -> (String, bool) {
    if let Some(model) = settings.built_in_ai() {
        return (model.name.to_string(), true);
    }
    let url = settings.llm_base_url.trim().trim_end_matches('/');
    let known = PROVIDERS
        .iter()
        .find(|(_, u, _)| *u == url)
        .map(|(name, ..)| name.to_string());
    let local = is_local(url);
    let other = || {
        if local {
            t("a local server", "שרת מקומי").to_string()
        } else {
            host(url).to_string()
        }
    };
    (known.unwrap_or_else(other), local)
}

/// How wide lists and fields are beside their title.
const CONTROL: f32 = 340.0;

/// A setting picked from a list. `add` draws the options.
fn choice(
    ui: &mut egui::Ui,
    title: &str,
    about: (&str, egui::Color32),
    current: &str,
    add: impl FnOnce(&mut egui::Ui),
) {
    ui::setting(ui, title, about, CONTROL, |ui| {
        let width = ui.available_width();
        ui::select(ui, title, current, width, 48.0, add);
    });
}

/// A setting typed into a field.
fn typed(ui: &mut egui::Ui, title: &str, value: &mut String, secret: bool) -> bool {
    ui::setting(ui, title, PLAIN, CONTROL, |ui| {
        let width = ui.available_width();
        ui::field(ui, value, "", width, true, secret).changed()
    })
}

/// No explanation under the title.
const PLAIN: (&str, egui::Color32) = ("", ui::MUTED);

/// The title of a group of settings on a page.
fn group(ui: &mut egui::Ui, title: &str) {
    ui.add_space(16.0);
    ui::text(ui, title, font(18.0, Weight::Semi), ui::TEXT);
}

/// A list whose lines can be taken out, the newest first. `text` gives a line and what to say
/// about it. True when one was taken out.
fn removable<T>(
    ui: &mut egui::Ui,
    items: &mut Vec<T>,
    text: impl Fn(&T) -> (String, String),
) -> bool {
    let mut remove = None;
    for (i, item) in items.iter().enumerate().rev() {
        let (item, about) = text(item);
        if i + 1 < items.len() {
            ui.add_space(-16.0);
        }
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
        if !ui.is_rect_visible(rect) {
            continue;
        }
        let (mut cross, mut name) = (rect, rect);
        cross.set_width(44.0);
        name.set_width(rect.width() - 44.0);
        if lang::rtl() {
            name = name.translate(vec2(44.0, 0.0));
        } else {
            cross = cross.translate(vec2(rect.width() - 44.0, 0.0));
        }
        // The cross itself, not the space around it, ends with the fields.
        cross = cross.translate(vec2(if lang::rtl() { -16.0 } else { 16.0 }, 0.0));
        let label = tr!("Remove {item}", "הסרת {item}");
        let id = ui.scope_id().with(("remove", i));
        let none = egui::Color32::TRANSPARENT;
        if ui::icon_button_at(ui, cross, id, Icon::Close, &label, none, ui::SOFT).clicked() {
            remove = Some(i);
        }
        let place = egui::UiBuilder::new().max_rect(name).layout(ui::reading());
        let mut line = ui.new_child(place);
        let face = font(16.0, Weight::Regular);
        ui::name(&mut line, &item, face.clone(), ui::TEXT);
        if !about.is_empty() {
            let about = bidi::fit(line.ctx(), &about, &face, line.available_width());
            ui::text(&mut line, &about, face, ui::MUTED);
        }
    }
    if let Some(i) = remove {
        items.remove(i);
    }
    remove.is_some()
}

impl HedApp {
    pub(super) fn settings_side(&mut self, ui: &mut egui::Ui) {
        self.brand(ui);
        ui.add_space(12.0);
        let back = t("Back to meetings", "חזרה לפגישות");
        if ui::nav_item(ui, back, false, None, 44.0).clicked() {
            self.view = View::Home;
        }
        ui.add_space(16.0);
        ui.spacing_mut().item_spacing.y = 4.0;
        for section in Section::ALL {
            let on = self.section == section;
            if ui::nav_item(ui, section.title(), on, None, 44.0).clicked() && !on {
                self.section = section;
                self.heard = None;
                self.confirm_dictionary = false;
                self.refresh_devices();
            }
        }
        ui.add_space(28.0);
        let (text, out) = self.where_data_goes();
        egui::Frame::new()
            .inner_margin(Margin::symmetric(12, 0))
            .show(ui, |ui| {
                ui.with_layout(ui::stacked(), |ui| {
                    ui::para(ui, &text, 14.0, if out { ui::OTHER } else { ui::MUTED });
                });
            });
    }

    /// What leaves this computer, as things are set now, and whether anything does.
    fn where_data_goes(&self) -> (String, bool) {
        let (provider, local) = provider(&self.settings);
        let drive = self.account.is_some()
            && (self.settings.drive_new_meetings || self.meetings.iter().any(|m| m.drive));
        let mut out = Vec::new();
        if !local {
            out.push(tr!(
                "To write the summary, your transcript and notes are sent to {provider}.",
                "לצורך הסיכום, התמליל וההערות נשלחים אל {provider}."
            ));
            if self.settings.dictation_enabled && self.settings.dictation_ai_cleanup {
                out.push(tr!(
                    "Dictated text is sent there too.",
                    "גם הטקסט שמכתיבים נשלח לשם."
                ));
            }
        }
        if drive {
            out.push(
                t(
                    "Notes and transcripts are copied to your Google Drive.",
                    "ההערות והתמלילים מועתקים ל-Google Drive שלך.",
                )
                .into(),
            );
        }
        if out.is_empty() {
            let nothing = t("Nothing leaves your computer.", "שום דבר לא יוצא מהמחשב.");
            return (nothing.into(), false);
        }
        (out.join(" "), true)
    }

    pub(super) fn settings_view(&mut self, ui: &mut egui::Ui) {
        let section = self.section;
        // Each page keeps its own place when scrolled.
        let changed = ui
            .push_id(section.title(), |ui| {
                let mut changed = false;
                page(ui, 720.0, |ui| {
                    ui::text(ui, section.title(), font(32.0, Weight::Bold), ui::TEXT);
                    ui.add_space(8.0);
                    ui.spacing_mut().item_spacing.y = 16.0;
                    changed = match section {
                        Section::General => self.general_settings(ui),
                        Section::Recording => self.recording_settings(ui),
                        Section::Transcription => self.transcription_settings(ui),
                        Section::Dictionary => self.dictionary_settings(ui),
                        Section::Summary => self.summary_settings(ui),
                        Section::Dictation => self.dictation_settings(ui),
                        Section::Files => self.file_settings(ui),
                    };
                });
                changed
            })
            .inner;
        if changed {
            self.apply_settings();
        }
    }

    fn general_settings(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        let name = |l: Lang| if l == Lang::English { "English" } else { "עברית" };
        let title = t("Interface language", "שפת הממשק");
        let current = name(self.settings.interface);
        let mut language = false;
        choice(ui, title, PLAIN, current, |ui| {
            for l in [Lang::English, Lang::Hebrew] {
                language |= ui::pick(ui, &mut self.settings.interface, l, name(l));
            }
        });
        if language {
            lang::set(self.settings.interface);
            self.status.clear();
            changed = true;
        }
        if ui::switch_row(
            ui,
            &mut self.settings.open_at_login,
            t("Open when the computer starts", "פתיחה כשהמחשב נדלק"),
            t(
                "In the background, without a window. Hed can only notice calls while it's running.",
                "ברקע, בלי לפתוח חלון. Hed מזהה שיחות רק כשהוא פועל.",
            ),
        ) {
            crate::background::login::set(self.settings.open_at_login);
            changed = true;
        }
        if self.tray.is_some() {
            let (title, about) = if cfg!(target_os = "macos") {
                (
                    t("Stay in the menu bar", "להישאר בשורת התפריטים"),
                    t(
                        "Closing the window doesn't close Hed. To close it, use its icon at the top of the screen.",
                        "סגירת החלון לא סוגרת את Hed. כדי לסגור אותו, לוחצים על האייקון שלו למעלה.",
                    ),
                )
            } else {
                (
                    t("Stay near the clock", "להישאר ליד השעון"),
                    t(
                        "Closing the window doesn't close Hed. To close it, right-click its icon near the clock.",
                        "סגירת החלון לא סוגרת את Hed. כדי לסגור אותו, לוחצים לחיצה ימנית על האייקון שלו ליד השעון.",
                    ),
                )
            };
            changed |= ui::switch_row(ui, &mut self.settings.keep_running, title, about);
        }
        changed
    }

    fn recording_settings(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        let options = [
            (OnCall::Ask, t("Ask me if I want to record", "לשאול אותי אם להקליט")),
            (
                OnCall::Record,
                t("Record until the call ends", "להקליט לבד עד סוף השיחה"),
            ),
            (OnCall::Nothing, t("Do nothing", "לא לעשות כלום")),
        ];
        let now = self.settings.on_call;
        let current = options.iter().find(|(v, _)| *v == now).map_or("", |o| o.1);
        let title = t("When a call starts", "כשמתחילה שיחה");
        choice(ui, title, PLAIN, current, |ui| {
            for (value, label) in options {
                changed |= ui::pick(ui, &mut self.settings.on_call, value, label);
            }
        });
        if self.settings.on_call == OnCall::Record || !self.settings.record_always.is_empty() {
            ui::para(
                ui,
                t(
                    "In many places everyone on the call has to know, or agree, that it's recorded.",
                    "במקומות רבים כל המשתתפים בשיחה צריכים לדעת שמקליטים אותה, או להסכים לכך.",
                ),
                14.0,
                ui::WARN,
            );
        }
        self.titles_request(ui);
        if let Some(note) = &self.calls_note {
            ui::para(ui, note, 14.0, ui::WARN);
        }
        if self.settings.on_call != OnCall::Record {
            changed |= self.always_record(ui);
        }
        changed |= self.sound_settings(ui);
        changed
    }

    /// Asks for the permission without which recordings can't be named after their call.
    pub(super) fn titles_request(&mut self, ui: &mut egui::Ui) {
        if self.titles_allowed {
            return;
        }
        ui.add_space(8.0);
        ui::card(ui, ui::PANEL, 14, Margin::same(18), |ui| {
            ui::text(
                ui,
                t(
                    "Name each recording after its call",
                    "לתת לכל הקלטה את כותרת השיחה",
                ),
                font(16.0, Weight::Semi),
                ui::TEXT,
            );
            ui::para(
                ui,
                t(
                    "Hed reads the title from the call's window, only on this Mac. macOS needs you to allow it: press Allow, open System Settings and turn on Hed under Accessibility.",
                    "Hed קורא את הכותרת מהחלון של השיחה, רק על המק הזה. צריך לאשר את זה במק: לוחצים על אישור, פותחים את הגדרות המערכת ומדליקים את Hed תחת Accessibility.",
                ),
                14.0,
                ui::SOFT,
            );
            ui.add_space(4.0);
            if ui::button(ui, t("Allow", "אישור"), Kind::Outline).clicked() {
                crate::calls::ask_for_titles();
            }
        });
    }

    /// The calls to record without asking, by title or participant.
    fn always_record(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        group(ui, t("Always record, without asking", "להקליט תמיד, בלי לשאול"));
        let rules = &mut self.settings.record_always;
        changed |= removable(ui, rules, |rule| (rule.clone(), String::new()));
        ui::row(ui, 48.0, |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let hint = if cfg!(target_os = "macos") {
                t(
                    "Title, name, email or acme.com",
                    "כותרת, שם, מייל או acme.com",
                )
            } else {
                t("Title, such as Weekly sync", "כותרת, למשל פגישה שבועית")
            };
            let add = t("Add to the list", "הוספה לרשימה");
            let width = ui.available_width()
                - 8.0
                - ui::button_width(ui.ctx(), None, add, Kind::Outline);
            let r = ui::field(ui, &mut self.new_rule, hint, width, false, false);
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let typed = self.new_rule.trim().to_string();
            let some = !typed.is_empty();
            let add = ui::button_with(ui, None, add, Kind::Outline, some, 48.0).clicked();
            if some && (add || enter) {
                self.new_rule.clear();
                if !rules.contains(&typed) {
                    rules.push(typed);
                    changed = true;
                }
            }
        });
        #[cfg(target_os = "macos")]
        {
            changed |= self.calendar_setting(ui);
        }
        changed
    }

    #[cfg(target_os = "macos")]
    fn calendar_setting(&mut self, ui: &mut egui::Ui) -> bool {
        let about = if self.settings.use_calendar && self.calendar_allowed {
            t(
                "Use Google Calendar? Add your account in System Settings > Internet Accounts.",
                "משתמשים ב-Google Calendar? מוסיפים את החשבון תחת System Settings > Internet Accounts.",
            )
        } else {
            t(
                "Reads the Mac's Calendar app, only on this Mac. Without it, Hed knows only a call's title.",
                "קורא את היומן של המק, ורק על המק הזה. בלי זה Hed יודע רק את כותרת השיחה.",
            )
        };
        let changed = ui::switch_row(
            ui,
            &mut self.settings.use_calendar,
            t("Know who is in a call from Calendar", "לזהות משתתפים לפי היומן"),
            about,
        );
        if changed && self.settings.use_calendar {
            ask_for_calendar(&self.bus);
        }
        if self.settings.use_calendar && !self.calendar_allowed {
            ui::para(
                ui,
                t(
                    "macOS doesn't let Hed read the calendar. Allow full access for Hed under Privacy & Security > Calendars.",
                    "ה-Mac לא מאפשר ל-Hed לקרוא את היומן. מאשרים ל-Hed גישה מלאה תחת Privacy & Security > Calendars.",
                ),
                14.0,
                ui::WARN,
            );
            let open = t("Open System Settings", "פתיחת הגדרות המערכת");
            if ui::button(ui, open, Kind::Outline).clicked() {
                open_url(
                    "x-apple.systempreferences:com.apple.preference.security?Privacy_Calendars",
                );
            }
        }
        changed
    }

    /// Which devices to record, and a test that both sides are heard.
    fn sound_settings(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        group(ui, t("Sound", "קול"));
        let usual = t("Default microphone", "מיקרופון ברירת המחדל");
        let chosen = &mut self.settings.mic_device;
        let inputs = &self.inputs;
        let current = chosen
            .as_ref()
            .and_then(|id| inputs.iter().find(|d| &d.id == id))
            .map_or(usual, |d| &d.name)
            .to_string();
        choice(ui, t("My microphone", "המיקרופון שלי"), PLAIN, &current, |ui| {
            changed |= ui::pick(ui, chosen, None, usual);
            for d in inputs {
                changed |= ui::pick(ui, chosen, Some(d.id.clone()), &d.name);
            }
        });
        let off = t("Don't record", "לא להקליט");
        let usual = t("What my computer plays", "מה שהמחשב משמיע");
        let chosen = &mut self.settings.system_audio;
        let outputs = &self.outputs;
        let current = match &*chosen {
            SystemAudio::Off => off.to_string(),
            SystemAudio::DefaultOutput => usual.to_string(),
            SystemAudio::Device(id) => outputs
                .iter()
                .chain(inputs)
                .find(|d| &d.id == id)
                .map_or(id, |d| &d.name)
                .clone(),
        };
        choice(ui, t("The other side", "הצד השני"), PLAIN, &current, |ui| {
            changed |= ui::pick(ui, chosen, SystemAudio::DefaultOutput, usual);
            changed |= ui::pick(ui, chosen, SystemAudio::Off, off);
            ui::help(ui, t("Outputs", "יציאות שמע"));
            for d in outputs {
                changed |= ui::pick(ui, chosen, SystemAudio::Device(d.id.clone()), &d.name);
            }
            ui::help(
                ui,
                t(
                    "Inputs (monitor or loopback devices)",
                    "כניסות שמע (התקני monitor או loopback)",
                ),
            );
            for d in inputs {
                changed |= ui::pick(ui, chosen, SystemAudio::Device(d.id.clone()), &d.name);
            }
        });
        let off = self.settings.system_audio == SystemAudio::Off;
        if changed {
            self.heard = None;
            if self.sound_test.is_some() {
                self.test_sound();
            }
        }
        self.sound_test_row(ui);
        let deaf = self.heard.is_some_and(|h| h.them == Some(false));
        if off || deaf {
            ui::help(ui, system_audio_help());
        }
        changed
    }

    fn sound_test_row(&mut self, ui: &mut egui::Ui) {
        let testing = self.sound_test.is_some();
        let two = match &self.sound_test {
            Some(test) => test.system.is_some(),
            None => self.settings.system_audio != SystemAudio::Off,
        };
        ui::row(ui, 44.0, |ui| {
            let (rect, _) =
                ui.allocate_exact_size(vec2(super::window::LEVELS as f32 * 6.0, 44.0), Sense::hover());
            if testing {
                ui::wave(ui.painter(), rect, &self.wave_bars(two), 20.0);
            } else {
                let mut faint = ui.painter().clone();
                faint.multiply_opacity(0.4);
                let still = [(0.0, two.then_some(0.0)); super::window::LEVELS];
                ui::wave(&faint, rect, &still, 20.0);
            }
            ui.with_layout(ui::reading_end(), |ui| {
                let label = if testing {
                    t("Stop the test", "עצירת הבדיקה")
                } else {
                    t("Test the sound", "בדיקת קול")
                };
                // A recording already uses the devices.
                let free = self.session.is_none();
                if ui::button_with(ui, None, label, Kind::Outline, free, 44.0).clicked() {
                    if testing {
                        self.end_sound_test();
                    } else {
                        self.test_sound();
                    }
                }
            });
        });
        if let Some(test) = &self.sound_test {
            if let Some(w) = &test.warning {
                ui::para(ui, w, 14.0, ui::WARN);
            }
            ui::help(
                ui,
                if two {
                    t(
                        "Say something, and play something on the computer.",
                        "אומרים משהו, ומשמיעים משהו במחשב.",
                    )
                } else {
                    t("Say something.", "אומרים משהו.")
                },
            );
        } else if let Some(heard) = self.heard {
            let (text, color) = match (heard.me, heard.them) {
                (true, Some(true)) => (
                    t("Both sides were heard.", "שני הצדדים נשמעו."),
                    ui::ACCENT,
                ),
                (true, None) => (
                    t("Your microphone was heard.", "המיקרופון נשמע."),
                    ui::ACCENT,
                ),
                (true, Some(false)) => (
                    t(
                        "Your microphone was heard, but nothing from the computer.",
                        "המיקרופון נשמע, אבל לא נשמע כלום מהמחשב.",
                    ),
                    ui::WARN,
                ),
                (false, Some(true)) => (
                    t(
                        "The computer was heard, but nothing from your microphone.",
                        "המחשב נשמע, אבל לא נשמע כלום מהמיקרופון.",
                    ),
                    ui::WARN,
                ),
                (false, _) => (t("Nothing was heard.", "לא נשמע כלום."), ui::WARN),
            };
            ui::para(ui, text, 14.0, color);
        }
    }

    fn transcription_settings(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        let title = t("Spoken language", "שפת השיחה");
        let current = LANGUAGES
            .iter()
            .find(|(code, ..)| *code == self.settings.language)
            .map_or(self.settings.language.clone(), |(_, en, he)| {
                t(en, he).to_string()
            });
        choice(ui, title, PLAIN, &current, |ui| {
            for (code, en, he) in LANGUAGES {
                changed |= ui::pick(ui, &mut self.settings.language, code.to_string(), t(en, he));
            }
        });
        let label = |(name, size, english, hebrew): &(&str, &str, &'static str, &'static str)| {
            let about = t(english, hebrew);
            if models::is_downloaded(name) {
                format!("{about} (\u{2066}{name}\u{2069})")
            } else {
                format!("{about} (\u{2066}{name}, {size}\u{2069})")
            }
        };
        let chosen = &mut self.settings.whisper_model;
        let current = models::MODELS
            .iter()
            .find(|m| m.0 == *chosen)
            .map_or(chosen.clone(), label);
        choice(ui, t("Accuracy", "דיוק"), PLAIN, &current, |ui| {
            for m in models::MODELS {
                changed |= ui::pick(ui, chosen, m.0.to_string(), &label(m));
            }
        });
        let name = self.settings.whisper_model.clone();
        if name.ends_with(".en") && !["en", "auto"].contains(&self.settings.language.as_str()) {
            ui::para(
                ui,
                t(
                    "English-only models can't transcribe other languages.",
                    "מודלים לאנגלית בלבד לא יכולים לתמלל שפות אחרות.",
                ),
                14.0,
                ui::WARN,
            );
        }
        self.download_control(
            ui,
            &name,
            &tr!(
                "Download \u{2066}{name}\u{2069}",
                "הורדת \u{2066}{name}\u{2069}"
            ),
        );
        if self.settings.language.split(',').any(|l| l == "he") {
            let size = models::HEBREW_SIZE;
            let about = if models::is_downloaded(models::HEBREW) {
                t(
                    "ivrit.ai's model. English keeps the model above.",
                    "המודל של ivrit.ai. אנגלית מתומללת עם המודל שנבחר למעלה.",
                )
                .to_string()
            } else {
                tr!(
                    "ivrit.ai's model, a {size} download.",
                    "המודל של ivrit.ai, הורדה של \u{2066}{size}\u{2069}."
                )
            };
            changed |= ui::switch_row(
                ui,
                &mut self.settings.hebrew_model,
                t("More accurate Hebrew", "עברית מדויקת יותר"),
                &about,
            );
            if self.settings.hebrew_model {
                let label = t("Download the Hebrew model", "הורדת מודל העברית");
                self.download_control(ui, models::HEBREW, label);
            }
        }
        changed
    }

    /// A download button for a model that isn't here yet, or how far its download is.
    fn download_control(&mut self, ui: &mut egui::Ui, name: &str, label: &str) {
        match &self.download {
            Some((busy, done, total)) if busy == name => {
                ui::progress(ui, total.map_or(0.0, |t| *done as f32 / t.max(1) as f32));
                let mb = done / 1_000_000;
                ui::help(
                    ui,
                    &tr!(
                        "Downloading: {mb} MB so far",
                        "בהורדה: \u{2066}{mb} MB\u{2069} עד עכשיו"
                    ),
                );
            }
            other => {
                if models::is_downloaded(name) {
                    return;
                }
                // Only one filled button at a time: the main model comes first.
                let later = name == models::HEBREW
                    && !models::is_downloaded(&self.settings.whisper_model);
                let kind = if later { Kind::Outline } else { Kind::Primary };
                if ui::button_with(ui, None, label, kind, other.is_none(), 44.0).clicked() {
                    self.download = Some((name.to_string(), 0, None));
                    models::download(name.to_string(), self.bus.clone());
                }
            }
        }
    }

    fn dictionary_settings(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        ui::para(
            ui,
            t(
                "Names and terms that Hed should spell right in transcripts, summaries and dictation.",
                "שמות ומונחים ש-Hed צריך לכתוב נכון בתמלילים, בסיכומים ובהכתבה.",
            ),
            16.0,
            ui::SOFT,
        );
        let (name, local) = provider(&self.settings);
        if !local {
            ui::para(
                ui,
                &tr!(
                    "These words are sent to {name} together with the transcript.",
                    "המילים האלה נשלחות אל {name} יחד עם התמליל."
                ),
                14.0,
                ui::OTHER,
            );
        }
        if self.settings.hebrew_model && models::is_downloaded(models::HEBREW) {
            ui::help(
                ui,
                t(
                    "The accurate Hebrew model can't be told terms in advance. For Hebrew calls, also add how a word comes out wrong.",
                    "למודל העברית המדויק אי אפשר ללמד מונחים מראש. בשיחות בעברית כדאי להוסיף גם איך המילה נכתבת לא נכון.",
                ),
            );
        }
        ui::row(ui, 48.0, |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let add = t("Add", "הוספה");
            let button = ui::button_width(ui.ctx(), None, add, Kind::Primary);
            let width = (ui.available_width() - button - 16.0) / 2.0;
            let hint = t("Name or term", "שם או מונח");
            let term = ui::field(ui, &mut self.new_term, hint, width, false, false);
            let hint = t("Heard as (optional)", "מה נכתב במקומו (לא חובה)");
            let heard = ui::field(ui, &mut self.new_heard, hint, width, false, false);
            let enter = (term.lost_focus() || heard.lost_focus())
                && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let entry = Entry::new(&self.new_term, &self.new_heard);
            let some = entry.is_some();
            let add = ui::button_with(ui, None, add, Kind::Primary, some, 48.0).clicked();
            if let Some(entry) = entry.filter(|_| add || enter) {
                changed |= dictionary::add(&mut self.settings.dictionary, entry);
                self.new_term.clear();
                self.new_heard.clear();
                term.request_focus();
            }
        });
        let title = t("Add a whole list", "הוספת רשימה שלמה");
        let about = t(
            "A CSV file, chosen or dropped here. On each line a term, or: misspelling,correction",
            "קובץ CSV, בבחירה או בגרירה לכאן. בכל שורה מונח, או: טעות,תיקון",
        );
        let choose = t("Choose a file", "בחירת קובץ");
        let width = ui::button_width(ui.ctx(), None, choose, Kind::Outline);
        ui::setting(ui, title, (about, ui::MUTED), width, |ui| {
            if ui::button(ui, choose, Kind::Outline).clicked() {
                self.choose_dictionary_file();
            }
        });
        let dropped = ui.input(|i| i.raw.dropped_files.clone());
        for file in dropped {
            self.import_dictionary(file.path());
        }
        let n = self.settings.dictionary.len();
        if n == 0 {
            return changed;
        }
        group(ui, &tr!("In the dictionary: {n}", "במילון: {n}"));
        changed |= removable(ui, &mut self.settings.dictionary, |e| {
            let heard = e.heard.as_ref();
            let about = heard.map(|heard| tr!("instead of {heard}", "במקום {heard}"));
            (e.term.clone(), about.unwrap_or_default())
        });
        ui::wrapped(ui, 44.0, |ui| {
            if !self.confirm_dictionary {
                let label = t("Empty the dictionary", "ריקון המילון");
                self.confirm_dictionary = ui::button(ui, label, Kind::Ghost).clicked();
                return;
            }
            let label = t("Really remove every word?", "להסיר באמת את כל המילים?");
            if ui::button(ui, label, Kind::Danger).clicked() {
                self.settings.dictionary.clear();
                self.confirm_dictionary = false;
                changed = true;
            }
            if ui::button(ui, t("Keep", "להשאיר"), Kind::Ghost).clicked() {
                self.confirm_dictionary = false;
            }
        });
        changed
    }

    fn summary_settings(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        let address = |s: &Settings| s.llm_base_url.trim().trim_end_matches('/').to_string();
        let before = address(&self.settings);
        let (_, local) = provider(&self.settings);
        let built_in = self.settings.built_in_ai().is_some();
        let known = PROVIDERS.iter().find(|(_, url, _)| *url == before);
        let name = known.map_or_else(|| provider(&self.settings).0, |p| p.0.to_string());
        let sent = tr!(
            "Your transcript and notes are sent to {name}. The audio is not.",
            "התמליל וההערות נשלחים אל {name}. ההקלטה לא נשלחת."
        );
        let about = if local { PLAIN } else { (sent.as_str(), ui::OTHER) };
        let title = t("Who writes the summary", "מי כותב את הסיכום");
        choice(ui, title, about, &name, |ui| {
            for (option, url, model) in PROVIDERS {
                let on = *url == before;
                if ui::option(ui, option, on) && !on {
                    self.settings.llm_base_url = (*url).into();
                    self.settings.llm_model = if *url == local_ai::ADDRESS {
                        local_ai::Model::for_this_computer().id.into()
                    } else {
                        (*model).into()
                    };
                    self.edit_server = false;
                    changed = true;
                }
            }
        });
        if built_in {
            changed |= self.built_in_settings(ui);
        } else {
            let s = &mut self.settings;
            if !local {
                changed |= typed(ui, t("API key", "מפתח API"), &mut s.llm_api_key, true);
            }
            if self.edit_server {
                let title = t("Server address", "כתובת השרת");
                changed |= typed(ui, title, &mut s.llm_base_url, false);
                changed |= typed(ui, t("Model", "מודל"), &mut s.llm_model, false);
            }
        }
        // Permission to send by itself is for one server only.
        if before != address(&self.settings) {
            self.settings.set_external_auto_summary_allowed(false);
        }
        changed |= ui::switch_row(
            ui,
            &mut self.settings.auto_summary,
            t("Summarise every meeting when it ends", "לסכם לבד בסוף כל פגישה"),
            "",
        );
        let other = self.settings.built_in_ai().is_none()
            && !self.settings.llm_base_url.trim().is_empty();
        if other && self.settings.auto_summary {
            let (name, _) = provider(&self.settings);
            let mut allowed = self.settings.external_auto_summary_allowed();
            if ui::switch_row(
                ui,
                &mut allowed,
                &tr!("Also with {name}, by itself", "לסכם לבד גם דרך {name}"),
                t(
                    "Transcripts and notes, waiting and future ones, are sent without a click.",
                    "תמלילים והערות, גם כאלה שכבר ממתינים, יישלחו בלי לחיצה.",
                ),
            ) {
                self.settings.set_external_auto_summary_allowed(allowed);
                changed = true;
            }
        }
        if changed {
            self.llm_test = LlmTest::No;
        }
        if other || self.missing_ai().is_none() {
            self.llm_test_row(ui, other);
        }
        if other && provider(&self.settings).1 {
            ui::help(
                ui,
                t(
                    "Install Ollama from ollama.com, then run \"ollama pull llama3.2\". Any OpenAI-compatible server works too.",
                    "מתקינים את Ollama מהאתר ollama.com, ואז מריצים \u{2066}\"ollama pull llama3.2\"\u{2069}. כל שרת שתואם ל-OpenAI יעבוד גם.",
                ),
            );
        }
        changed
    }

    /// Which built-in model to use, and its download.
    fn built_in_settings(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        let Some(current) = self.settings.built_in_ai() else {
            return false;
        };
        let label = |model: &local_ai::Model| {
            let about = if model.id == local_ai::MODELS[0].id {
                t("Better, for 16 GB", "טוב יותר, ל-16 GB זיכרון")
            } else {
                t("Lighter, for 8 GB", "קל יותר, ל-8 GB זיכרון")
            };
            let name = model.name;
            format!("{about} (\u{2066}{name}\u{2069})")
        };
        choice(ui, t("Model", "מודל"), PLAIN, &label(current), |ui| {
            for model in &local_ai::MODELS {
                let on = current.id == model.id;
                if ui::option(ui, &label(model), on) && !on {
                    self.settings.llm_model = model.id.into();
                    changed = true;
                }
            }
        });
        self.ai_download_control(ui, None);
        changed
    }

    fn llm_test_row(&mut self, ui: &mut egui::Ui, server: bool) {
        ui::wrapped(ui, 44.0, |ui| {
            let idle = self.llm_test != LlmTest::Running;
            let label = t("Test connection", "בדיקת חיבור");
            if ui::button_with(ui, None, label, Kind::Outline, idle, 44.0).clicked() {
                self.test_llm();
            }
            if server && !self.edit_server {
                let label = t("Edit address and model", "עריכת כתובת ומודל");
                if ui::button(ui, label, Kind::Outline).clicked() {
                    self.edit_server = true;
                }
            }
            let (text, color) = match &self.llm_test {
                LlmTest::Running => (t("Testing the AI server", "בודק את שרת ה-AI"), ui::MUTED),
                LlmTest::Works => (t("The AI server works", "שרת ה-AI עובד"), ui::ACCENT),
                _ => return,
            };
            ui.add_space(8.0);
            ui::text(ui, text, font(16.0, Weight::Regular), color);
        });
        if let LlmTest::Failed(e) = &self.llm_test {
            ui::para(ui, e, 14.0, ui::WARN);
        }
    }

    fn test_llm(&mut self) {
        let cfg = LlmConfig::from(&self.settings);
        let bus = self.bus.clone();
        self.llm_test = LlmTest::Running;
        std::thread::spawn(move || {
            let result = llm::chat(&cfg, "Reply with the single word OK.", "Ping");
            bus.send(AppEvent::LlmTested(
                result.map(|_| ()).map_err(|e| format!("{e:#}")),
            ));
        });
    }

    fn dictation_settings(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = ui::switch_row(
            ui,
            &mut self.settings.dictation_enabled,
            t("Dictate in any app", "הכתבה בכל אפליקציה"),
            t(
                "Hold the shortcut, speak, let go. The text is pasted at your cursor.",
                "מחזיקים את הקיצור, מדברים ומשחררים. הטקסט מודבק במקום הסמן.",
            ),
        );
        if self.settings.dictation_enabled {
            ui::setting(ui, t("Shortcut", "הקיצור"), PLAIN, 240.0, shortcut_keys);
            let (name, local) = provider(&self.settings);
            let sent = tr!(
                "The dictated text is sent to {name}.",
                "הטקסט שמכתיבים נשלח אל {name}."
            );
            changed |= ui::switch_row(
                ui,
                &mut self.settings.dictation_ai_cleanup,
                t(
                    "Remove \"um\" and fix punctuation with AI",
                    "להסיר היסוסים ולתקן פיסוק עם AI",
                ),
                if local { "" } else { &sent },
            );
            if let Some(help) = dictation_help() {
                ui::help(ui, help);
            }
        }
        if let Some(note) = &self.dictation_note {
            ui::para(ui, note, 14.0, ui::WARN);
        }
        changed
    }

    fn file_settings(&mut self, ui: &mut egui::Ui) -> bool {
        let dir = self.root();
        let title = t("On this computer", "על המחשב");
        ui::text(ui, title, font(18.0, Weight::Semi), ui::TEXT);
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 0.0), ui::stacked(), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui::name(ui, &short_path(&dir), font(16.0, Weight::Medium), ui::TEXT);
            ui::help(
                ui,
                t(
                    "The audio is deleted once it's transcribed.",
                    "ההקלטה נמחקת אחרי התמלול.",
                ),
            );
            if self.settings.data_dir.is_some() {
                ui::help(
                    ui,
                    t(
                        "If iCloud, OneDrive or Dropbox syncs this folder, they get a copy too.",
                        "אם iCloud, OneDrive או Dropbox מסנכרנים את התיקייה הזאת, גם אצלם יש עותק.",
                    ),
                );
            }
        });
        // Files being recorded can't change folders.
        let idle = self.session.is_none() && self.transcriber.pending() == 0;
        ui::wrapped(ui, 44.0, |ui| {
            if ui::button(ui, t("Open the folder", "פתיחת התיקייה"), Kind::Outline).clicked() {
                let _ = std::fs::create_dir_all(&dir);
                open_path(&dir);
            }
            let label = t("Choose another folder", "בחירת תיקייה אחרת");
            if ui::button_with(ui, None, label, Kind::Outline, idle, 44.0).clicked() {
                self.choose_data_folder();
            }
            let usual = t("Use Documents/Hed", "חזרה ל-Documents/Hed");
            if self.settings.data_dir.is_some()
                && ui::button_with(ui, None, usual, Kind::Outline, idle, 44.0).clicked()
            {
                self.use_data_folder(None);
            }
        });
        let all = t("All meetings and transcripts", "כל הפגישות והתמלילים");
        ui::setting(ui, all, PLAIN, 200.0, |ui| {
            if ui::button(ui, t("Export to CSV", "ייצוא ל-CSV"), Kind::Outline).clicked() {
                self.export_csv(None);
            }
        });
        self.old_audio_row(ui);
        group(ui, "Google Drive");
        self.drive_settings(ui)
    }

    /// Meetings from before audio was deleted: theirs goes only when the person says so.
    fn old_audio_row(&mut self, ui: &mut egui::Ui) {
        let n = self.old_audio.len();
        if n == 0 {
            return;
        }
        ui.add_space(8.0);
        ui::para(
            ui,
            &tr!(
                "Meetings from earlier versions that still have their audio: {n}",
                "פגישות מגרסאות קודמות שההקלטה שלהן עדיין שמורה: {n}"
            ),
            15.0,
            ui::SOFT,
        );
        ui::wrapped(ui, 44.0, |ui| {
            if !self.confirm_old_audio {
                let label = t("Delete their audio", "מחיקת ההקלטות שלהן");
                let about = t(
                    "The notes and transcripts stay",
                    "ההערות והתמלילים נשארים",
                );
                if ui::tip(ui::button(ui, label, Kind::Outline), about).clicked() {
                    self.confirm_old_audio = true;
                }
                return;
            }
            let label = t("Really delete the audio?", "למחוק באמת את ההקלטות?");
            if ui::button(ui, label, Kind::Danger).clicked() {
                self.delete_old_audio();
            }
            if ui::button(ui, t("Keep", "להשאיר"), Kind::Ghost).clicked() {
                self.confirm_old_audio = false;
            }
        });
    }

    fn drive_settings(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        if let Some(account) = &self.account {
            let email = &account.email;
            ui::para(
                ui,
                &tr!("Connected as {email}", "מחובר בתור {email}"),
                16.0,
                ui::ACCENT,
            );
            changed |= ui::switch_row(
                ui,
                &mut self.settings.drive_new_meetings,
                t(
                    "Save every new meeting to Google Drive",
                    "שמירת כל פגישה חדשה ב-Google Drive",
                ),
                t(
                    "The notes and transcript, never the audio.",
                    "ההערות והתמליל, אף פעם לא ההקלטה.",
                ),
            );
            if let Some(e) = self.drive_error.clone() {
                ui::para(
                    ui,
                    &tr!("Last upload failed: {e}", "ההעלאה האחרונה נכשלה: {e}"),
                    14.0,
                    ui::WARN,
                );
                if ui::button(ui, t("Try the upload again", "ניסיון העלאה נוסף"), Kind::Outline).clicked() {
                    self.drive_error = None;
                    self.drive_queue = drive_ids(&self.meetings);
                    self.drive_wait = Instant::now();
                }
            }
            if ui::button(ui, t("Disconnect Google Drive", "ניתוק Google Drive"), Kind::Outline).clicked()
                && let Some(account) = self.account.take()
            {
                account.sign_out();
                self.drive_error = None;
                self.status = t(
                    "Google Drive is disconnected. Files already there stay.",
                    "Google Drive נותק. הקבצים שכבר שם נשארים.",
                )
                .into();
            }
        } else if let Some(cancel) = &self.signing_in {
            ui::row(ui, 44.0, |ui| {
                ui.spinner();
                ui::text(
                    ui,
                    t(
                        "Finish signing in to Google in your browser.",
                        "צריך להשלים את הכניסה ל-Google בדפדפן.",
                    ),
                    font(16.0, Weight::Regular),
                    ui::TEXT,
                );
                if ui::button(ui, t("Cancel", "ביטול"), Kind::Ghost).clicked() {
                    cancel.store(true, Ordering::Relaxed);
                }
            });
        } else {
            let ready = drive::client(&self.settings).is_some();
            let label = t("Connect Google Drive", "חיבור Google Drive");
            if ui::button_with(ui, None, label, Kind::Outline, ready, 44.0).clicked() {
                self.connect_drive();
            }
            if !ready {
                ui::help(
                    ui,
                    t(
                        "Optional. This copy of Hed has no Google sign-in built in, so it needs your own Google Cloud client.",
                        "לא חובה. בעותק הזה של Hed אין כניסה מובנית ל-Google, ולכן צריך client משלך ב-Google Cloud.",
                    ),
                );
            }
            // Only for a copy of Hed without a client, or with the person's own.
            let s = &mut self.settings;
            if !ready || !s.google_client_id.is_empty() || !s.google_client_secret.is_empty() {
                changed |= typed(ui, "Client ID", &mut s.google_client_id, false);
                changed |= typed(ui, "Client secret", &mut s.google_client_secret, true);
                let how = t("How to create a client", "איך יוצרים client");
                if ui::button(ui, how, Kind::Outline).clicked() {
                    open_url(DRIVE_GUIDE);
                }
            }
        }
        ui::help(
            ui,
            if self.account.is_some() {
                t(
                    "If you edit a document in Drive, a later change in Hed replaces your edit. Hed can only see the files it made.",
                    "אם עורכים מסמך ב-Drive, שינוי מאוחר יותר ב-Hed יחליף את העריכה. Hed רואה רק קבצים שהוא יצר.",
                )
            } else {
                t(
                    "Notes and transcripts are copied to a Hed folder in your own Drive. The audio is never uploaded.",
                    "ההערות והתמלילים מועתקים לתיקיית Hed ב-Drive שלך. ההקלטה אף פעם לא נשלחת.",
                )
            },
        );
        changed
    }
}

/// The folder without the way to the home folder: "Documents/Hed".
fn short_path(path: &std::path::Path) -> String {
    directories::UserDirs::new()
        .and_then(|u| {
            path.strip_prefix(u.home_dir())
                .ok()
                .map(|p| p.display().to_string())
        })
        .filter(|p| !p.is_empty())
        .unwrap_or_else(|| path.display().to_string())
}

const DRIVE_GUIDE: &str = "https://github.com/davsev/hed-recorder/blob/main/docs/google-drive.md";

fn system_audio_help() -> &'static str {
    if cfg!(target_os = "macos") {
        t(
            "macOS 14.6 or newer records what the computer plays; allow \"System Audio Recording\" when asked. On older macOS, install a loopback driver (such as BlackHole) and pick it as an input.",
            "מ-macOS 14.6 והלאה אפשר להקליט את מה שהמחשב משמיע. צריך לאשר \"System Audio Recording\" כשהמק שואל. בגרסאות ישנות יותר מתקינים דרייבר loopback (כמו BlackHole) ובוחרים אותו ככניסת שמע.",
        )
    } else if cfg!(target_os = "windows") {
        t(
            "Windows records what the computer plays.",
            "Windows מקליט את מה שהמחשב משמיע.",
        )
    } else {
        t(
            "On Linux pick the \"Monitor of …\" input of your speakers (PulseAudio/PipeWire). If it isn't listed, choose the \"pulse\" or \"default\" input and select the monitor in pavucontrol's Recording tab.",
            "ב-Linux בוחרים את הכניסה \"Monitor of …\" של הרמקולים (PulseAudio/PipeWire). אם היא לא ברשימה, בוחרים \"pulse\" או \"default\" ומגדירים את ה-monitor בלשונית Recording של pavucontrol.",
        )
    }
}

fn dictation_help() -> Option<&'static str> {
    if cfg!(target_os = "macos") {
        Some(t(
            "macOS will ask to allow Hed in Privacy & Security > Accessibility so it can paste for you.",
            "ה-Mac יבקש לאשר את Hed תחת Privacy & Security > Accessibility, כדי שיוכל להדביק את הטקסט.",
        ))
    } else if cfg!(target_os = "linux") {
        Some(t(
            "Works on X11. On Wayland the global shortcut may not reach Hed.",
            "עובד ב-X11. ב-Wayland ייתכן שהקיצור לא יגיע ל-Hed.",
        ))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_this_computer_counts_as_local() {
        for url in [
            "http://localhost:11434/v1",
            "http://127.0.0.1:8080",
            "http://[::1]:80/v1",
            "localhost:1234",
        ] {
            assert!(is_local(url), "{url}");
        }
        for url in [
            "https://api.groq.com/openai/v1",
            "https://localhost.example.com",
            "http://evil.com/localhost",
            "http://localhost@evil.com",
            "",
        ] {
            assert!(!is_local(url), "{url}");
        }
        assert_eq!(host("https://api.example.com:8443/v1"), "api.example.com");
    }
}
