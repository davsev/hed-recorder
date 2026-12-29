//! The settings page.

use egui::{Margin, Sense, Stroke, StrokeKind, vec2};

use super::window::{page, shortcut_keys, small_button};
use super::*;
use crate::lang::Lang;
use crate::settings::SystemAudio;
use crate::ui::{self, Icon, Kind, Weight, font, mono};

#[derive(Clone, Copy, PartialEq)]
pub enum Section {
    Recording,
    Calls,
    Transcription,
    Ai,
    Dictation,
    Files,
    Drive,
}

impl Section {
    const ALL: [Section; 7] = [
        Section::Recording,
        Section::Calls,
        Section::Transcription,
        Section::Ai,
        Section::Dictation,
        Section::Files,
        Section::Drive,
    ];

    fn title(self) -> &'static str {
        match self {
            Section::Recording => t("Recording", "הקלטה"),
            Section::Calls => t("Online meetings", "פגישות אונליין"),
            Section::Transcription => t("Transcription", "תמלול"),
            Section::Ai => t("AI notes", "סיכום עם AI"),
            Section::Dictation => t("Dictation", "הכתבה"),
            Section::Files => t("Your files", "הקבצים שלך"),
            Section::Drive => "Google Drive",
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

impl HedApp {
    pub(super) fn settings_side(&mut self, ui: &mut egui::Ui) {
        self.brand(ui);
        ui.add_space(16.0);
        if ui::button(ui, t("Back to meetings", "חזרה לפגישות"), Kind::Outline).clicked()
        {
            self.view = View::Home;
        }
        ui.add_space(12.0);
        ui.spacing_mut().item_spacing.y = 2.0;
        for section in Section::ALL {
            if ui::nav_item(ui, section.title(), false, None, 44.0).clicked() {
                self.scroll_to = Some(section);
            }
        }
        ui.add_space(24.0);
        ui.spacing_mut().item_spacing.y = 8.0;
        ui::text(
            ui,
            t("Interface language", "שפת הממשק"),
            font(14.0, Weight::Medium),
            ui::SOFT,
        );
        if self.language_switch(ui) {
            lang::set(self.settings.interface);
            self.status.clear();
            self.apply_settings();
        }
        ui.add_space(16.0);
        ui::help(
            ui,
            t("Changes save automatically.", "השינויים נשמרים אוטומטית."),
        );
    }

    fn language_switch(&mut self, ui: &mut egui::Ui) -> bool {
        let before = self.settings.interface;
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), 54.0), Sense::hover());
        ui.painter().rect(
            area,
            12.0,
            ui::PANEL,
            Stroke::new(1.0, ui::LINE),
            StrokeKind::Inside,
        );
        let inner = area.shrink(5.0);
        let half = vec2((inner.width() - 4.0) / 2.0, inner.height());
        for (i, value) in [Lang::English, Lang::Hebrew].into_iter().enumerate() {
            let place = if lang::rtl() { 1 - i } else { i };
            let min = inner.min + vec2(place as f32 * (half.x + 4.0), 0.0);
            let rect = egui::Rect::from_min_size(min, half);
            let label = if value == Lang::English {
                "English"
            } else {
                "עברית"
            };
            let r = ui.interact(rect, ui.scope_id().with(label), Sense::click());
            let on = before == value;
            r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, label));
            if on {
                ui.painter().rect_filled(rect, 9.0, ui::ACCENT);
            }
            if r.has_focus() {
                ui.painter().rect_stroke(
                    rect,
                    9.0,
                    Stroke::new(2.0, ui::ACCENT),
                    StrokeKind::Outside,
                );
            }
            let color = if on { ui::BG } else { ui::SOFT };
            let galley = crate::bidi::line(ui.ctx(), label, font(16.0, Weight::Semi), color, None);
            ui.painter()
                .galley(rect.center() - galley.size() / 2.0, galley, color);
            if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.settings.interface = value;
            }
        }
        before != self.settings.interface
    }

    pub(super) fn settings_view(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        page(ui, 900.0, |ui| {
            ui::text(
                ui,
                t("Settings", "הגדרות"),
                font(40.0, Weight::Bold),
                ui::TEXT,
            );
            ui.add_space(12.0);
            self.data_card(ui);
            for section in Section::ALL {
                ui.add_space(40.0);
                if self.scroll_to == Some(section) {
                    ui.scroll_to_cursor(Some(egui::Align::TOP));
                    self.scroll_to = None;
                }
                ui::heading(ui, section.title());
                changed |= match section {
                    Section::Recording => self.recording_settings(ui),
                    Section::Calls => self.call_settings(ui),
                    Section::Transcription => self.transcription_settings(ui),
                    Section::Ai => self.ai_settings(ui),
                    Section::Dictation => self.dictation_settings(ui),
                    Section::Files => {
                        self.file_settings(ui);
                        false
                    }
                    Section::Drive => self.drive_settings(ui),
                };
            }
        });
        if changed {
            self.apply_settings();
        }
    }

    /// Shows what stays on this computer and what goes out, as things are set now.
    fn data_card(&mut self, ui: &mut egui::Ui) {
        let (provider, local) = provider(&self.settings);
        let drive = self.account.is_some()
            && (self.settings.drive_new_meetings || self.meetings.iter().any(|m| m.drive));
        let mut flow = if local {
            t(
                "Recording, transcription and summaries all happen here.",
                "ההקלטה, התמלול והסיכום נעשים כאן.",
            )
            .to_string()
        } else {
            tr!(
                "Recording and transcription happen here. To write the summary, your transcript and notes are sent to {provider}.",
                "ההקלטה והתמלול נעשים כאן. לצורך הסיכום, התמליל וההערות נשלחים אל {provider}."
            )
        };
        if drive {
            flow += t(
                " Notes and transcripts are also copied to your Google Drive.",
                " ההערות והתמלילים מועתקים גם ל-Google Drive שלך.",
            );
        } else if local {
            flow += t(" Nothing leaves your computer.", " שום דבר לא יוצא מהמחשב.");
        }
        ui::card(ui, ui::PANEL, 20, Margin::same(28), |ui| {
            let art = if ui.available_width() > 620.0 {
                261.0 + 32.0
            } else {
                0.0
            };
            ui::row(ui, 84.0, |ui| {
                let size = vec2(ui.available_width() - art, 84.0);
                ui.allocate_ui_with_layout(size, ui::stacked(), |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    ui::text(
                        ui,
                        t("Your meetings stay yours", "הפגישות שלך נשארות שלך"),
                        font(28.0, Weight::Semi),
                        ui::TEXT,
                    );
                    ui::para(ui, &flow, 16.0, ui::SOFT);
                });
                if art > 0.0 {
                    ui.with_layout(ui::reading_end(), ui::conversation);
                }
            });
            ui.add_space(12.0);
            let mut inside = vec![
                (
                    t("Recording", "הקלטה"),
                    t("Deleted once transcribed", "נמחקת אחרי התמלול").to_string(),
                ),
                (
                    t("Transcription", "תמלול"),
                    format!("\u{2066}Whisper {}\u{2069}", self.settings.whisper_model),
                ),
            ];
            let mut outside = Vec::new();
            let summary = (t("Summary", "סיכום"), provider);
            if local {
                inside.push(summary)
            } else {
                outside.push(summary)
            }
            if drive {
                outside.push((
                    "Google Drive",
                    t("Notes and transcripts", "הערות ותמלילים").to_string(),
                ));
            }
            let full = ui.available_width();
            let out = if outside.is_empty() {
                0.0
            } else {
                (full * 0.3).max(190.0)
            };
            let beside = full > 560.0;
            let boxes = |ui: &mut egui::Ui| {
                let width = if beside && out > 0.0 {
                    full - out - 16.0
                } else {
                    full
                };
                place_box(
                    ui,
                    width,
                    t("Your computer", "המחשב שלך"),
                    &inside,
                    ui::ACCENT,
                    false,
                );
                if out > 0.0 {
                    let width = if beside { out } else { full };
                    place_box(
                        ui,
                        width,
                        t("Outside your computer", "מחוץ למחשב שלך"),
                        &outside,
                        ui::OTHER,
                        true,
                    );
                }
            };
            if beside {
                let layout = ui::reading().with_cross_align(egui::Align::TOP);
                ui.allocate_ui_with_layout(vec2(full, 0.0), layout, |ui| {
                    ui.spacing_mut().item_spacing.x = 16.0;
                    boxes(ui);
                });
            } else {
                boxes(ui);
            }
        });
    }

    fn recording_settings(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        ui.add_space(8.0);
        ui::grid(ui, 300.0, 24.0, 2, |ui, i| {
            let width = ui.available_width();
            let mine = i == 0;
            let title = if mine {
                t("Me: microphone", "אני: המיקרופון")
            } else {
                t("Them: computer audio", "הצד השני: שמע המחשב")
            };
            ui::row(ui, 24.0, |ui| {
                ui::speaker_mark(ui, mine);
                ui::text(ui, title, font(16.0, Weight::Medium), ui::TEXT);
            });
            if mine {
                let usual = t("Default microphone", "מיקרופון ברירת המחדל");
                let chosen = &mut self.settings.mic_device;
                let inputs = &self.inputs;
                let current = chosen
                    .as_ref()
                    .and_then(|id| inputs.iter().find(|d| &d.id == id))
                    .map_or(usual, |d| &d.name)
                    .to_string();
                ui::select(ui, title, &current, width, 48.0, |ui| {
                    changed |= ui::pick(ui, chosen, None, usual);
                    for d in inputs {
                        changed |= ui::pick(ui, chosen, Some(d.id.clone()), &d.name);
                    }
                });
            } else {
                let off = t("Off: microphone only", "כבוי: מיקרופון בלבד");
                let usual = t(
                    "What my computer plays (default output)",
                    "מה שהמחשב משמיע (פלט ברירת המחדל)",
                );
                let chosen = &mut self.settings.system_audio;
                let (inputs, outputs) = (&self.inputs, &self.outputs);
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
                ui::select(ui, title, &current, width, 48.0, |ui| {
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
            }
        });
        ui.add_space(4.0);
        ui::help(
            ui,
            t(
                "Headphones give the cleanest transcript.",
                "אוזניות נותנות את התמליל הנקי ביותר.",
            ),
        );
        ui::help(ui, system_audio_help());
        if small_button(ui, t("Refresh devices", "רענון ההתקנים")).clicked() {
            self.inputs = audio::input_devices();
            self.outputs = audio::output_devices();
        }
        changed
    }

    fn call_settings(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        ui::para(
            ui,
            t(
                "When a call starts in Google Meet, Slack, Zoom, Teams or another meeting app:",
                "כשמתחילה שיחה ב-Google Meet, Slack, Zoom, Teams או באפליקציית פגישות אחרת:",
            ),
            16.0,
            ui::MUTED,
        );
        let options = [
            (
                OnCall::Ask,
                t("Ask me if I want to record", "לשאול אותי אם להקליט"),
            ),
            (
                OnCall::Record,
                t(
                    "Record by itself, and stop after the call",
                    "להקליט לבד, ולעצור אחרי השיחה",
                ),
            ),
            (
                OnCall::Nothing,
                t(
                    "Do nothing: I press New meeting",
                    "לא לעשות כלום: מתחילים עם פגישה חדשה",
                ),
            ),
        ];
        list(ui, |ui| {
            for (i, (value, label)) in options.iter().enumerate() {
                let on = self.settings.on_call == *value;
                let clicked = ui::radio_row(ui, on, i + 1 == options.len(), label, |ui| {
                    ui::text(ui, label, font(16.0, Weight::Regular), ui::TEXT);
                });
                if clicked && !on {
                    self.settings.on_call = *value;
                    changed = true;
                }
            }
        });
        if self.settings.on_call != OnCall::Record {
            changed |= self.always_record(ui);
        }
        if self.settings.on_call == OnCall::Record || !self.settings.record_always.is_empty() {
            ui::warning(
                ui,
                t(
                    "In many places everyone on the call has to know, or agree, that it's recorded.",
                    "במקומות רבים כל המשתתפים בשיחה צריכים לדעת שמקליטים אותה, או להסכים לכך.",
                ),
            );
        }
        ui.add_space(8.0);
        ui::para(
            ui,
            t(
                "Hed can only notice a call while it's running:",
                "Hed יכול לזהות שיחה רק כשהוא פועל:",
            ),
            16.0,
            ui::MUTED,
        );
        if ui::switch_row(
            ui,
            &mut self.settings.open_at_login,
            t("Open when the computer starts", "פתיחה כשהמחשב נדלק"),
            t(
                "Hed starts in the background when you sign in, without its window.",
                "Hed עולה ברקע כשנכנסים למחשב, בלי לפתוח חלון.",
            ),
            |_| {},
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
            changed |= ui::switch_row(ui, &mut self.settings.keep_running, title, about, |_| {});
        }
        self.titles_request(ui);
        ui::help(ui, calls_help());
        if let Some(note) = &self.calls_note {
            ui::para(ui, note, 14.0, ui::WARN);
        }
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
        ui.add_space(8.0);
        let title = t("Always record, without asking", "להקליט תמיד, בלי לשאול");
        ui::text(ui, title, font(16.0, Weight::Medium), ui::TEXT);
        ui::help(
            ui,
            if cfg!(target_os = "macos") {
                t(
                    "Calls with one of these in their title, or in a participant's name or email. For everyone at a company, enter its domain, such as acme.com.",
                    "שיחות שאחד מאלה מופיע בכותרת שלהן, או בשם או במייל של משתתף. כדי לכלול חברה שלמה כותבים את הדומיין שלה, למשל acme.com.",
                )
            } else {
                t(
                    "Calls with one of these in their title.",
                    "שיחות שאחד מאלה מופיע בכותרת שלהן.",
                )
            },
        );
        let rules = &mut self.settings.record_always;
        if !rules.is_empty() {
            let mut remove = None;
            list(ui, |ui| {
                for (i, rule) in rules.iter().enumerate() {
                    let (rect, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::hover());
                    if i > 0 {
                        let line = Stroke::new(1.0, ui::LINE);
                        ui.painter().hline(rect.x_range(), rect.top(), line);
                    }
                    let inner = rect.shrink2(vec2(18.0, 4.0));
                    let place = egui::UiBuilder::new()
                        .id_salt(("rule", i))
                        .max_rect(inner)
                        .layout(ui::reading_end());
                    let mut row = ui.new_child(place);
                    let label = tr!("Remove {rule}", "הסרת {rule}");
                    if ui::icon_button(&mut row, Icon::Close, &label).clicked() {
                        remove = Some(i);
                    }
                    let rest = row.available_size();
                    row.allocate_ui_with_layout(rest, ui::reading(), |ui| {
                        ui::name(ui, rule, font(16.0, Weight::Regular), ui::TEXT);
                    });
                }
            });
            if let Some(i) = remove {
                rules.remove(i);
                changed = true;
            }
        }
        ui::row(ui, 48.0, |ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            let hint = if cfg!(target_os = "macos") {
                t("Title, name or email", "כותרת, שם או מייל")
            } else {
                t("Title, such as Weekly sync", "כותרת, למשל פגישה שבועית")
            };
            let width = (ui.available_width() - 120.0).min(420.0);
            let r = ui::field(ui, &mut self.new_rule, hint, width, false, false);
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let typed = self.new_rule.trim().to_string();
            let some = !typed.is_empty();
            let add = t("Add", "הוספה");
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
        let changed = ui::switch_row(
            ui,
            &mut self.settings.use_calendar,
            t(
                "Know who is in a call from Calendar",
                "לדעת מי בשיחה לפי היומן",
            ),
            t(
                "Reads the Mac's Calendar app, only on this Mac.",
                "קורא את אפליקציית היומן של המק, ורק על המק הזה.",
            ),
            |_| {},
        );
        if changed && self.settings.use_calendar {
            ask_for_calendar(&self.bus);
        }
        if !self.settings.use_calendar {
            ui::help(
                ui,
                t(
                    "Without it, Hed knows only a call's title.",
                    "בלי זה Hed יודע רק את כותרת השיחה.",
                ),
            );
        } else if self.calendar_allowed {
            ui::help(
                ui,
                t(
                    "Use Google Calendar? Add your account in System Settings > Internet Accounts.",
                    "משתמשים ב-Google Calendar? מוסיפים את החשבון תחת System Settings > Internet Accounts.",
                ),
            );
        } else {
            ui::para(
                ui,
                t(
                    "macOS doesn't let Hed read the calendar. Allow full access for Hed under Privacy & Security > Calendars.",
                    "ה-Mac לא מאפשר ל-Hed לקרוא את היומן. מאשרים ל-Hed גישה מלאה תחת Privacy & Security > Calendars.",
                ),
                14.0,
                ui::WARN,
            );
            if small_button(ui, t("Open System Settings", "פתיחת הגדרות המערכת")).clicked()
            {
                open_url(
                    "x-apple.systempreferences:com.apple.preference.security?Privacy_Calendars",
                );
            }
        }
        changed
    }

    fn transcription_settings(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        ui::para(
            ui,
            t(
                "Runs on this computer. The audio is never sent anywhere.",
                "רץ על המחשב הזה. ההקלטה לא נשלחת לשום מקום.",
            ),
            16.0,
            ui::MUTED,
        );
        ui.add_space(8.0);
        ui::text(
            ui,
            t("Whisper model", "מודל Whisper"),
            font(16.0, Weight::Medium),
            ui::TEXT,
        );
        let busy = self.download.as_ref().map(|(name, ..)| name.clone());
        list(ui, |ui| {
            for (i, (name, size, english, hebrew)) in models::MODELS.iter().enumerate() {
                let on = self.settings.whisper_model == *name;
                let status = if busy.as_deref() == Some(*name) {
                    Some((t("Downloading", "בהורדה"), ui::OTHER))
                } else {
                    models::is_downloaded(name).then(|| (t("Downloaded", "מותקן"), ui::ACCENT))
                };
                let clicked = ui::radio_row(ui, on, i + 1 == models::MODELS.len(), name, |ui| {
                    cell(ui, 136.0, |ui| {
                        ui::text(ui, name, mono(15.0), ui::TEXT);
                    });
                    ui::text(
                        ui,
                        t(english, hebrew),
                        font(15.0, Weight::Regular),
                        ui::SOFT,
                    );
                    ui.with_layout(ui::reading_end(), |ui| {
                        cell_end(ui, 68.0, |ui| {
                            ui::text(
                                ui,
                                &format!("\u{2066}{size}\u{2069}"),
                                mono(14.0),
                                ui::MUTED,
                            );
                        });
                        if let Some((text, color)) = status {
                            ui::text(ui, text, font(14.0, Weight::Regular), color);
                        }
                    });
                });
                if clicked && !on {
                    self.settings.whisper_model = name.to_string();
                    changed = true;
                }
            }
        });
        let name = self.settings.whisper_model.clone();
        self.download_control(
            ui,
            &name,
            &tr!(
                "Download \u{2066}{name}\u{2069}",
                "הורדת \u{2066}{name}\u{2069}"
            ),
        );
        ui.add_space(12.0);
        let hebrew = self.settings.language.split(',').any(|l| l == "he");
        ui::grid(ui, 300.0, 24.0, if hebrew { 2 } else { 1 }, |ui, i| {
            if i == 0 {
                let title = t("Spoken language", "שפת השיחה");
                ui::text(ui, title, font(16.0, Weight::Medium), ui::TEXT);
                let current = LANGUAGES
                    .iter()
                    .find(|(code, ..)| *code == self.settings.language)
                    .map_or(self.settings.language.clone(), |(_, en, he)| {
                        t(en, he).to_string()
                    });
                let width = ui.available_width().min(438.0);
                ui::select(ui, title, &current, width, 48.0, |ui| {
                    for (code, en, he) in LANGUAGES {
                        changed |=
                            ui::pick(ui, &mut self.settings.language, code.to_string(), t(en, he));
                    }
                });
            } else {
                ui.add_space(26.0);
                let size = models::HEBREW_SIZE;
                changed |= ui::switch_row(
                    ui,
                    &mut self.settings.hebrew_model,
                    t("ivrit.ai's Hebrew model", "מודל עברית של ivrit.ai"),
                    &tr!(
                        "Much better Hebrew. A {size} download.",
                        "עברית מדויקת בהרבה. הורדה של \u{2066}{size}\u{2069}."
                    ),
                    |_| {},
                );
            }
        });
        if hebrew && self.settings.hebrew_model {
            let label = t("Download the Hebrew model", "הורדת מודל העברית");
            if models::is_downloaded(models::HEBREW) {
                ui::help(
                    ui,
                    t(
                        "The Hebrew model is downloaded. English keeps the model above.",
                        "מודל העברית מותקן. אנגלית מתומללת עם המודל שנבחר למעלה.",
                    ),
                );
            }
            self.download_control(ui, models::HEBREW, label);
        }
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
                if ui::button_with(ui, None, label, Kind::Primary, other.is_none(), 44.0).clicked()
                {
                    self.download = Some((name.to_string(), 0, None));
                    models::download(name.to_string(), self.bus.clone());
                }
            }
        }
    }

    fn ai_settings(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        ui::para(
            ui,
            t(
                "Hed's own AI is the default. It runs on your computer, with nothing else to install.",
                "ברירת המחדל היא ה-AI של Hed. הוא רץ על המחשב שלך, בלי להתקין שום דבר נוסף.",
            ),
            16.0,
            ui::MUTED,
        );
        ui.add_space(8.0);
        changed |= ui::switch_row(
            ui,
            &mut self.settings.auto_summary,
            t("Write the summary when a meeting ends", "לכתוב סיכום בסוף כל פגישה"),
            t(
                "Built-in AI starts automatically; other servers require separate permission.",
                "ה-AI המובנה מופעל אוטומטית; שרתים אחרים דורשים אישור נפרד.",
            ),
            |_| {},
        );
        ui.add_space(8.0);
        let current = self.settings.llm_base_url.trim().trim_end_matches('/').to_string();
        ui::grid(ui, 150.0, 10.0, PROVIDERS.len(), |ui, i| {
            let (name, url, model) = PROVIDERS[i];
            let on = current == url;
            if provider_card(ui, name, is_local(url), on) && !on {
                self.settings.llm_base_url = url.into();
                self.settings.set_external_auto_summary_allowed(false);
                self.settings.llm_model = if url == local_ai::ADDRESS {
                    local_ai::Model::for_this_computer().id.into()
                } else {
                    model.into()
                };
                changed = true;
            }
        });
        if self.settings.built_in_ai().is_some() {
            changed |= self.built_in_settings(ui);
            if changed {
                self.llm_test = LlmTest::No;
            }
            if self.missing_ai().is_none() {
                self.llm_test_row(ui);
            }
            return changed;
        }
        let local = is_local(&self.settings.llm_base_url);
        if !local {
            ui::warning(
                ui,
                t(
                    "With this provider, your transcript and notes are sent to it to write the summary. The audio itself is not sent.",
                    "כשהספק הזה נבחר, התמליל וההערות שלך נשלחים אליו כדי להכין את הסיכום. ההקלטה עצמה לא נשלחת.",
                ),
            );
        }
        ui.add_space(8.0);
        let previous_endpoint = self.settings.llm_base_url.clone();
        ui::grid(ui, 240.0, 20.0, if local { 2 } else { 3 }, |ui, i| {
            let s = &mut self.settings;
            changed |= match i {
                0 => ui::labelled(
                    ui,
                    t("Server address", "כתובת השרת"),
                    &mut s.llm_base_url,
                    false,
                ),
                1 => ui::labelled(ui, t("Model", "מודל"), &mut s.llm_model, false),
                _ => ui::labelled(ui, t("API key", "מפתח API"), &mut s.llm_api_key, true),
            };
        });
        if previous_endpoint != self.settings.llm_base_url {
            self.settings.set_external_auto_summary_allowed(false);
        }
        if self.settings.built_in_ai().is_none() && !self.settings.llm_base_url.trim().is_empty() {
            ui.add_space(8.0);
            let mut allowed = self.settings.external_auto_summary_allowed();
            if ui::switch_row(
                ui,
                &mut allowed,
                t("Allow automatic summaries on this server", "לאפשר סיכומים אוטומטיים בשרת הזה"),
                t(
                    "Allows sending pending and future transcripts and notes without a click.",
                    "מאפשר שליחת תמלילים והערות ממתינים ועתידיים ללא לחיצה נוספת.",
                ),
                |_| {},
            ) {
                self.settings.set_external_auto_summary_allowed(allowed);
                changed = true;
            }
        }
        if changed {
            self.llm_test = LlmTest::No;
        }
        self.llm_test_row(ui);
        if local {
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
        ui.add_space(8.0);
        list(ui, |ui| {
            for (i, model) in local_ai::MODELS.iter().enumerate() {
                let on = current.id == model.id;
                let busy = self.ai_download.as_ref().is_some_and(|d| d.id == model.id);
                let status = if busy {
                    Some((t("Downloading", "בהורדה"), ui::OTHER))
                } else {
                    model
                        .is_downloaded()
                        .then(|| (t("Downloaded", "מותקן"), ui::ACCENT))
                };
                let about = if i == 0 {
                    t("Better summaries, for 16 GB of memory", "סיכומים טובים יותר, ל-16 GB זיכרון")
                } else {
                    t("Lighter, for 8 GB of memory", "קל יותר, ל-8 GB זיכרון")
                };
                let last = i + 1 == local_ai::MODELS.len();
                let clicked = ui::radio_row(ui, on, last, model.name, |ui| {
                    cell(ui, 136.0, |ui| {
                        ui::text(ui, model.name, mono(15.0), ui::TEXT);
                    });
                    ui::text(ui, about, font(15.0, Weight::Regular), ui::SOFT);
                    ui.with_layout(ui::reading_end(), |ui| {
                        cell_end(ui, 68.0, |ui| {
                            let size = format!("\u{2066}{}\u{2069}", model.size());
                            ui::text(ui, &size, mono(14.0), ui::MUTED);
                        });
                        if let Some((text, color)) = status {
                            ui::text(ui, text, font(14.0, Weight::Regular), color);
                        }
                    });
                });
                if clicked && !on {
                    self.settings.llm_model = model.id.into();
                    changed = true;
                }
            }
        });
        self.ai_download_control(ui, None);
        changed
    }

    fn llm_test_row(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui::row(ui, 44.0, |ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            let idle = self.llm_test != LlmTest::Running;
            if ui::button_with(
                ui,
                None,
                t("Test connection", "בדיקת חיבור"),
                Kind::Outline,
                idle,
                44.0,
            )
            .clicked()
            {
                self.test_llm();
            }
            match &self.llm_test {
                LlmTest::Running => {
                    ui::text(
                        ui,
                        t("Testing the AI server", "בודק את שרת ה-AI"),
                        font(16.0, Weight::Regular),
                        ui::ACCENT,
                    );
                }
                LlmTest::Works => {
                    ui::text(
                        ui,
                        t("The AI server works", "שרת ה-AI עובד"),
                        font(16.0, Weight::Regular),
                        ui::ACCENT,
                    );
                }
                _ => {}
            }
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
            shortcut_keys,
        );
        changed |= ui::switch_row(
            ui,
            &mut self.settings.dictation_ai_cleanup,
            t("Tidy dictated text with AI", "ניקוי הטקסט עם AI"),
            t(
                "Removes \"um\" and fixes punctuation, using the AI provider you chose.",
                "מסיר היסוסים ומתקן פיסוק, דרך ספק ה-AI שבחרת.",
            ),
            |_| {},
        );
        ui::help(ui, dictation_help());
        if let Some(note) = &self.dictation_note {
            ui::para(ui, note, 14.0, ui::WARN);
        }
        changed
    }

    fn file_settings(&mut self, ui: &mut egui::Ui) {
        let dir = self.root();
        ui::card(ui, ui::PANEL, 14, Margin::symmetric(18, 14), |ui| {
            ui::row(ui, 52.0, |ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                let (rect, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
                ui::icon(ui.painter(), rect, Icon::Folder, ui::ACCENT);
                ui.with_layout(ui::reading_end(), |ui| {
                    if ui::button(ui, t("Open folder", "פתיחת התיקייה"), Kind::Outline).clicked() {
                        let _ = std::fs::create_dir_all(&dir);
                        open_path(&dir);
                    }
                    ui.allocate_ui_with_layout(vec2(ui.available_width(), 46.0), ui::stacked(), |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui::name(ui, &short_path(&dir), mono(15.0), ui::TEXT);
                        ui::help(ui, t("Each meeting is a folder with its notes and transcript. The audio is deleted once it's transcribed.", "כל פגישה היא תיקייה עם ההערות והתמליל. ההקלטה נמחקת אחרי התמלול."));
                    });
                });
            });
        });
        // Files being recorded can't change folders.
        let idle = self.session.is_none() && self.transcriber.pending() == 0;
        ui::wrapped(ui, 44.0, |ui| {
            if ui::button_with(
                ui,
                None,
                t("Choose another folder", "בחירת תיקייה אחרת"),
                Kind::Outline,
                idle,
                44.0,
            )
            .clicked()
            {
                self.choose_data_folder();
            }
            let usual = t("Use Documents/Hed", "חזרה ל-Documents/Hed");
            if self.settings.data_dir.is_some()
                && ui::button_with(ui, None, usual, Kind::Outline, idle, 44.0).clicked()
            {
                self.use_data_folder(None);
            }
            let about = t(
                "All meetings and transcripts as spreadsheets",
                "כל הפגישות והתמלילים כגיליונות",
            );
            if ui::tip(
                ui::button(ui, t("Export all to CSV", "ייצוא הכל ל-CSV"), Kind::Outline),
                about,
            )
            .clicked()
            {
                self.export_csv(None);
            }
        });
        ui::help(
            ui,
            t(
                "Recurring meetings share a folder. If iCloud, OneDrive or Dropbox syncs the folder you choose, they get a copy too.",
                "לכל פגישה חוזרת יש תיקייה משלה. אם iCloud, OneDrive או Dropbox מסנכרנים את התיקייה שבחרת, גם אצלם יהיה עותק.",
            ),
        );
        self.old_audio_row(ui);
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
                |_| {},
            );
            if let Some(e) = self.drive_error.clone() {
                ui::para(
                    ui,
                    &tr!("Last upload failed: {e}", "ההעלאה האחרונה נכשלה: {e}"),
                    14.0,
                    ui::WARN,
                );
                if small_button(ui, t("Try again", "ניסיון נוסף")).clicked() {
                    self.drive_error = None;
                    self.drive_queue = drive_ids(&self.meetings);
                    self.drive_wait = Instant::now();
                }
            }
            if ui::button(ui, t("Disconnect", "ניתוק"), Kind::Outline).clicked()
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
            ui.add_space(4.0);
            ui::grid(ui, 240.0, 20.0, 2, |ui, i| {
                let s = &mut self.settings;
                changed |= if i == 0 {
                    ui::labelled(ui, "Client ID", &mut s.google_client_id, false)
                } else {
                    ui::labelled(ui, "Client secret", &mut s.google_client_secret, true)
                };
            });
            if small_button(ui, t("How to create one", "איך יוצרים client")).clicked() {
                open_url(DRIVE_GUIDE);
            }
        }
        ui::help(
            ui,
            t(
                "Notes and transcripts go straight from this computer to a Hed folder in your own Drive, as Google Docs. The audio is never uploaded. Hed can only see the files it made. If you edit a document in Drive, a later change in Hed replaces your edit.",
                "ההערות והתמלילים עוברים ישירות מהמחשב הזה לתיקיית Hed ב-Drive שלך, כמסמכי Google Docs. ההקלטה אף פעם לא נשלחת. Hed רואה רק קבצים שהוא יצר. אם עורכים מסמך ב-Drive, שינוי מאוחר יותר ב-Hed יחליף את העריכה.",
            ),
        );
        changed
    }
}

/// One of the boxes that show where data is.
fn place_box(
    ui: &mut egui::Ui,
    width: f32,
    title: &str,
    items: &[(&str, String)],
    color: egui::Color32,
    dashed: bool,
) {
    ui.allocate_ui_with_layout(vec2(width, 0.0), ui::stacked(), |ui| {
        ui.set_width(width);
        let frame = egui::Frame::new()
            .inner_margin(Margin::same(16))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.with_layout(ui::stacked(), |ui| {
                    ui::text(ui, title, font(14.0, Weight::Semi), color);
                    ui.add_space(4.0);
                    ui::grid(ui, 130.0, 12.0, items.len(), |ui, i| {
                        let (name, about) = &items[i];
                        ui::card(ui, ui::RAISED, 10, Margin::symmetric(16, 12), |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            ui::text(ui, name, font(16.0, Weight::Semi), ui::TEXT);
                            ui::name(ui, about, font(14.0, Weight::Regular), ui::MUTED);
                        });
                    });
                });
            });
        let rect = frame.response.rect.shrink(0.75);
        let stroke = Stroke::new(1.5, color);
        if dashed {
            let corners = [
                rect.left_top(),
                rect.right_top(),
                rect.right_bottom(),
                rect.left_bottom(),
                rect.left_top(),
            ];
            ui.painter()
                .extend(egui::Shape::dashed_line(&corners, stroke, 6.0, 5.0));
        } else {
            ui.painter()
                .rect_stroke(rect, 16.0, stroke, StrokeKind::Middle);
        }
    });
}

/// Rows in a rounded box.
fn list(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    ui::card(ui, ui::PANEL, 14, Margin::ZERO, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        add(ui);
    });
}

/// Fixed-width space whose content starts at the reading side.
fn cell(ui: &mut egui::Ui, width: f32, add: impl FnOnce(&mut egui::Ui)) {
    ui.allocate_ui_with_layout(vec2(width, 24.0), ui::reading(), |ui| {
        ui.set_min_width(width);
        add(ui);
    });
}

/// The same, with the content at the far side.
fn cell_end(ui: &mut egui::Ui, width: f32, add: impl FnOnce(&mut egui::Ui)) {
    ui.allocate_ui_with_layout(vec2(width, 24.0), ui::reading_end(), |ui| {
        ui.set_min_width(width);
        add(ui);
    });
}

fn provider_card(ui: &mut egui::Ui, name: &str, local: bool, on: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 68.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name));
    let color = if local { ui::ACCENT } else { ui::OTHER };
    let (fill, edge) = if on {
        (ui::RAISED, color)
    } else {
        (ui::PANEL, ui::LINE)
    };
    let edge = if response.has_focus() || (response.hovered() && !on) {
        ui::OUTLINE
    } else {
        edge
    };
    ui.painter()
        .rect(rect, 12.0, fill, Stroke::new(1.5, edge), StrokeKind::Inside);
    let inner = rect.shrink2(vec2(16.0, 10.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(ui::stacked()));
    child.spacing_mut().item_spacing.y = 2.0;
    ui::text(&mut child, name, font(16.0, Weight::Semi), ui::TEXT);
    let place = if local {
        t("On your computer", "על המחשב שלך")
    } else {
        t("Transcript is sent to it", "התמליל נשלח אליו")
    };
    ui::text(&mut child, place, font(14.0, Weight::Regular), color);
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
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

fn calls_help() -> &'static str {
    if cfg!(target_os = "macos") {
        t(
            "Hed only looks at which app is using the microphone, and the title of its window, on this Mac.",
            "Hed בודק רק איזו אפליקציה משתמשת במיקרופון ומה כותרת החלון שלה, על המק הזה.",
        )
    } else if cfg!(target_os = "linux") {
        t(
            "Hed only looks at which app is using the microphone, on this computer. In a browser it can't tell which site the call is on, so it asks.",
            "Hed בודק רק איזו אפליקציה משתמשת במיקרופון, על המחשב הזה. בדפדפן אי אפשר לדעת באיזה אתר השיחה, ולכן הוא שואל.",
        )
    } else {
        t(
            "Hed only looks at which app is using the microphone and the title of its window, on this computer.",
            "Hed בודק רק איזו אפליקציה משתמשת במיקרופון ומה כותרת החלון שלה, על המחשב הזה.",
        )
    }
}

fn dictation_help() -> &'static str {
    if cfg!(target_os = "macos") {
        t(
            "macOS will ask to allow Hed in Privacy & Security > Accessibility so it can paste for you.",
            "ה-Mac יבקש לאשר את Hed תחת Privacy & Security > Accessibility, כדי שיוכל להדביק את הטקסט.",
        )
    } else if cfg!(target_os = "linux") {
        t(
            "Works on X11. On Wayland the global shortcut may not reach Hed.",
            "עובד ב-X11. ב-Wayland ייתכן שהקיצור לא יגיע ל-Hed.",
        )
    } else {
        t(
            "Your clipboard is put back after the text is pasted.",
            "אחרי ההדבקה, מה שהיה בלוח חוזר אליו.",
        )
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
