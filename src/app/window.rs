//! The main window: meetings at the side, the open meeting (or the settings) next to them.

use egui::{Margin, Sense, vec2};

use super::*;
use crate::bidi;
use crate::store::Speaker;
use crate::ui::{self, Icon, Kind, Weight, font, mono};

/// How many bars the sound waves have.
pub const LEVELS: usize = 16;

impl HedApp {
    pub(super) fn window(&mut self, ui: &mut egui::Ui) {
        let side = if lang::rtl() {
            egui::Panel::right("side")
        } else {
            egui::Panel::left("side")
        };
        let frame = egui::Frame::new().fill(ui::BG).inner_margin(Margin {
            left: 16,
            right: 16,
            top: 20,
            bottom: 16,
        });
        side.resizable(false)
            .exact_size(272.0)
            .frame(frame)
            .show(ui, |ui| {
                ui.with_layout(ui::stacked(), |ui| {
                    if self.view == View::Settings {
                        self.settings_side(ui);
                    } else {
                        self.meetings_side(ui);
                    }
                });
            });
        self.message_bar(ui);
        let frame = egui::Frame::new().fill(ui::BG);
        egui::CentralPanel::default()
            .frame(frame)
            .show(ui, |ui| match &self.view {
                View::Home => self.home(ui),
                View::Settings => self.settings_view(ui),
                View::Meeting(id) => {
                    let id = id.clone();
                    self.meeting_view(ui, id);
                }
            });
    }

    pub(super) fn brand(&mut self, ui: &mut egui::Ui) {
        ui::row(ui, 44.0, |ui| {
            ui.add_space(4.0);
            let (rect, _) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::hover());
            ui::logo(ui.painter(), rect);
            ui::text(ui, "Hed", font(26.0, Weight::Bold), ui::TEXT);
            ui.with_layout(ui::reading_end(), |ui| {
                let label = t("Minimise Hed", "מזעור Hed");
                if ui::icon_button(ui, Icon::Down, label).clicked() {
                    ui.ctx()
                        .send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                }
            });
        });
    }

    fn meetings_side(&mut self, ui: &mut egui::Ui) {
        self.brand(ui);
        ui.add_space(8.0);
        let wide = ui.available_width();
        if let Some(s) = &self.session {
            let label = tr!("Stop  {}", "עצירה  {}", clock(s.elapsed().as_secs()));
            if wide_button(ui, wide, Some(Icon::Stop), &label, Kind::Chip).clicked() {
                self.stop_meeting();
            }
        } else if wide_button(
            ui,
            wide,
            Some(Icon::Dot),
            t("New meeting", "פגישה חדשה"),
            Kind::Chip,
        )
        .clicked()
        {
            self.start_meeting();
        }
        self.dictation_line(ui);
        ui.add_space(4.0);
        self.series_picker(ui);
        let mut open: Option<String> = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .max_height(ui.available_height() - 60.0)
            .show(ui, |ui| {
                ui.with_layout(ui::stacked(), |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    if self.meetings.is_empty() {
                        ui::help(ui, t("No meetings yet.", "אין עדיין פגישות."));
                    }
                    let mut last_day = String::new();
                    for m in &self.meetings {
                        if self.series_filter.is_some() && m.series != self.series_filter {
                            continue;
                        }
                        let day = lang::day(&m.created);
                        if day != last_day {
                            ui.add_space(10.0);
                            ui::help(ui, &day);
                            last_day = day;
                        }
                        let selected = self.view == View::Meeting(m.id.clone());
                        let recording = self.session.as_ref().is_some_and(|s| s.meeting_id == m.id);
                        if ui::nav_item(
                            ui,
                            &m.title,
                            selected,
                            recording.then_some(Icon::Dot),
                            40.0,
                        )
                        .clicked()
                        {
                            open = Some(m.id.clone());
                        }
                    }
                });
            });
        if let Some(id) = open {
            self.open_meeting(id);
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
            if ui::nav_item(
                ui,
                t("Settings", "הגדרות"),
                false,
                Some(Icon::Sliders),
                44.0,
            )
            .clicked()
            {
                self.open_settings();
            }
        });
    }

    fn dictation_line(&self, ui: &mut egui::Ui) {
        if !self.settings.dictation_enabled {
            return;
        }
        let shortcut = dictation::SHORTCUT;
        let (text, color) = match &self.dictation_state {
            DictationState::Listening => (
                t(
                    "Listening. Let go to paste.",
                    "מקשיב. שחרור מדביק את הטקסט.",
                )
                .to_string(),
                ui::ACCENT,
            ),
            DictationState::Transcribing => (t("Transcribing", "מתמלל").to_string(), ui::ACCENT),
            _ if self.dictation_note.is_some() => (
                t("Dictation unavailable", "ההכתבה לא זמינה").to_string(),
                ui::MUTED,
            ),
            _ => (
                tr!(
                    "Dictate anywhere: hold {shortcut}",
                    "הכתבה בכל מקום: החזקה של \u{2066}{shortcut}\u{2069}"
                ),
                ui::MUTED,
            ),
        };
        ui::para(ui, &text, 13.0, color);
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
        let all = t("All meetings", "כל הפגישות");
        let current = self.series_filter.clone().unwrap_or_else(|| all.into());
        let width = ui.available_width();
        ui::select(
            ui,
            t("Recurring meeting", "פגישה חוזרת"),
            &current,
            width,
            40.0,
            |ui| {
                ui::pick(ui, &mut self.series_filter, None, all);
                for name in &names {
                    ui::pick(ui, &mut self.series_filter, Some(name.clone()), name);
                }
            },
        );
        if let Some(series) = self.series_filter.clone() {
            ui::wrapped(ui, 36.0, |ui| {
                if small_button(ui, t("Open folder", "פתיחת התיקייה")).clicked() {
                    open_path(&self.root().join(store::folder_name(&series)));
                }
                let about = t(
                    "Save these meetings as spreadsheets in their folder",
                    "שמירת הפגישות האלה כגיליונות בתיקייה שלהן",
                );
                if ui::tip(small_button(ui, t("Export CSV", "ייצוא ל-CSV")), about).clicked()
                {
                    self.export_csv(Some(series));
                }
            });
        }
    }

    fn message_bar(&mut self, ui: &mut egui::Ui) {
        if self.error.is_none() && self.status.is_empty() {
            return;
        }
        let frame = egui::Frame::new()
            .fill(ui::PANEL)
            .inner_margin(Margin::symmetric(24, 8));
        egui::Panel::bottom("messages")
            .frame(frame)
            .show(ui, |ui| self.message(ui));
    }

    /// The last error, or else what Hed just did.
    pub(super) fn message(&mut self, ui: &mut egui::Ui) {
        let (text, color) = match &self.error {
            Some(e) => (e.clone(), ui::WARN),
            None => (self.status.clone(), ui::MUTED),
        };
        let mut dismiss = false;
        let size = vec2(ui.available_width(), 24.0);
        ui.allocate_ui_with_layout(size, ui::reading_end(), |ui| {
            if self.error.is_some() {
                dismiss = small_button(ui, t("Dismiss", "סגירה")).clicked();
            }
            let rest = vec2(ui.available_width(), 24.0);
            ui.allocate_ui_with_layout(rest, ui::stacked(), |ui| ui::para(ui, &text, 14.0, color));
        });
        if dismiss {
            self.error = None;
        }
    }

    fn home(&mut self, ui: &mut egui::Ui) {
        page(ui, 720.0, |ui| {
            ui.add_space(40.0);
            ui::conversation(ui);
            ui.add_space(12.0);
            ui::para_with(
                ui,
                t(
                    "Your meetings, written down for you",
                    "הפגישות שלך, כתובות בשבילך",
                ),
                font(36.0, Weight::Bold),
                ui::TEXT,
            );
            ui::para(
                ui,
                if self.settings.on_call == OnCall::Nothing || self.calls_note.is_some() {
                    t(
                        "Press New meeting when a call starts, and type a few notes if you like. Hed transcribes on your computer and turns it all into a clear summary.",
                        "לוחצים על פגישה חדשה כשהשיחה מתחילה, ואפשר לכתוב כמה הערות. Hed מתמלל על המחשב שלך והופך הכל לסיכום ברור.",
                    )
                } else {
                    t(
                        "Hed notices when a call starts and asks whether to record it. Press New meeting to record anything else. It transcribes on your computer and turns it all into a clear summary.",
                        "Hed מזהה כששיחה מתחילה ושואל אם להקליט. כדי להקליט כל דבר אחר לוחצים על פגישה חדשה. התמלול נעשה על המחשב שלך, והכל הופך לסיכום ברור.",
                    )
                },
                16.0,
                ui::SOFT,
            );
            ui.add_space(12.0);
            if self.session.is_none() {
                let label = t("New meeting", "פגישה חדשה");
                if ui::button_with(ui, Some(Icon::Dot), label, Kind::Primary, true, 48.0).clicked()
                {
                    self.start_meeting();
                }
            }
            self.titles_request(ui);
            ui.add_space(28.0);
            ui::heading(ui, t("Dictation", "הכתבה"));
            ui::para(
                ui,
                t(
                    "In any app, hold the shortcut, speak and let go. Tap it once for hands-free, and again to finish.",
                    "בכל אפליקציה, מחזיקים את הקיצור, מדברים ומשחררים. לחיצה קצרה מתחילה בלי להחזיק, ולחיצה נוספת מסיימת.",
                ),
                16.0,
                ui::MUTED,
            );
            shortcut_keys(ui);
            if let Some(note) = &self.dictation_note {
                ui::para(ui, note, 14.0, ui::WARN);
            }
            if !self.dictation_history.is_empty() {
                ui.add_space(16.0);
                ui::text(
                    ui,
                    t("Recently dictated", "הוכתב לאחרונה"),
                    font(16.0, Weight::Semi),
                    ui::TEXT,
                );
                for text in self.dictation_history.iter().take(5) {
                    ui::row(ui, 40.0, |ui| {
                        if small_button(ui, t("Copy", "העתקה")).clicked() {
                            ui.ctx().copy_text(text.clone());
                        }
                        ui::name(ui, text, font(16.0, Weight::Regular), ui::BODY);
                    });
                }
            }
        });
    }

    fn meeting_view(&mut self, ui: &mut egui::Ui, id: String) {
        let root = self.root();
        let recording = self.session.as_ref().is_some_and(|s| s.meeting_id == id);
        let writing = self.writing_notes.contains(&id);
        let Some(idx) = self.meetings.iter().position(|m| m.id == id) else {
            self.view = View::Home;
            return;
        };
        let mut changed = false;
        let mut action: Option<&'static str> = None;
        let frame = egui::Frame::new().inner_margin(Margin {
            left: 40,
            right: 40,
            top: 28,
            bottom: 12,
        });
        frame.show(ui, |ui| {
            ui.set_max_width(ui.available_width().min(960.0));
            ui.with_layout(ui::stacked(), |ui| {
                let m = &mut self.meetings[idx];
                changed |= title_field(ui, &mut m.title);
                let when = format!("{}, {}", lang::day(&m.created), m.created.format("%H:%M"));
                let about = if recording {
                    t(
                        "Recording and transcribing on your computer",
                        "מקליט ומתמלל על המחשב שלך",
                    )
                    .to_string()
                } else {
                    tr!(
                        "{when} · {} min",
                        "{when} · {} דק'",
                        m.duration_secs.div_ceil(60)
                    )
                };
                ui::para(ui, &about, 14.0, ui::MUTED);
                if recording {
                    self.recording_row(ui, &mut action);
                }
                ui.add_space(6.0);
                let has_audio = !session::audio_files(&self.meetings[idx].dir(&root)).is_empty();
                let transcribing = self.transcribing.contains_key(&id);
                ui::wrapped(ui, 44.0, |ui| {
                    let written = self.meetings[idx].enhanced.is_some();
                    // An empty summary tab has this button itself.
                    if !recording && (written || self.tab != Tab::Summary) {
                        let label = write_label(writing, written);
                        let kind = if written {
                            Kind::Outline
                        } else {
                            Kind::Primary
                        };
                        let r = ui::button_with(ui, None, label, kind, !writing, 44.0);
                        if ui::tip(r, &self.written_with()).clicked() {
                            action = Some("write");
                        }
                    }
                    if ui::button(ui, t("Copy", "העתקה"), Kind::Outline).clicked() {
                        ui.ctx().copy_text(self.meetings[idx].to_markdown());
                        self.status =
                            t("Copied the notes as Markdown.", "ההערות הועתקו כ-Markdown.").into();
                    }
                    if ui::button(ui, t("Open folder", "פתיחת התיקייה"), Kind::Outline).clicked()
                    {
                        open_path(&self.meetings[idx].dir(&root));
                    }
                    if recording {
                        return;
                    }
                    // The audio is deleted once it's transcribed.
                    if has_audio && !transcribing {
                        let again = ui::button(ui, t("Transcribe again", "תמלול מחדש"), Kind::Outline);
                        let about = t(
                            "Run the saved audio through the speech model again",
                            "הרצת ההקלטה השמורה שוב דרך מודל התמלול",
                        );
                        if ui::tip(again, about).clicked() {
                            action = Some("retranscribe");
                        }
                    }
                    if self.confirm_delete.as_deref() == Some(id.as_str()) {
                        if ui::button(ui, t("Really delete?", "למחוק באמת?"), Kind::Danger)
                            .clicked()
                        {
                            action = Some("delete");
                        }
                        if ui::button(ui, t("Keep", "להשאיר"), Kind::Ghost).clicked() {
                            self.confirm_delete = None;
                        }
                    } else if ui::button(ui, t("Delete", "מחיקה"), Kind::Ghost).clicked() {
                        self.confirm_delete = Some(id.clone());
                    }
                });
                if self.confirm_delete.as_deref() == Some(id.as_str())
                    && self.meetings[idx].drive_link.is_some()
                {
                    ui::help(
                        ui,
                        t(
                            "The copy in Google Drive stays.",
                            "העותק ב-Google Drive נשאר.",
                        ),
                    );
                }
                changed |= self.filing_row(ui, idx);
                if has_audio && !recording && !transcribing && self.meetings[idx].drop_audio {
                    ui::help(
                        ui,
                        t(
                            "The transcript is empty or not complete, so the audio is still saved. It's deleted once Transcribe again works.",
                            "התמליל ריק או לא שלם, ולכן ההקלטה עדיין שמורה. היא תימחק אחרי תמלול מחדש שמצליח.",
                        ),
                    );
                }
                self.pending_line(ui);
                ui.add_space(4.0);
                let mut tabs = meeting_tabs(recording);
                tabs.push((Tab::Ask, t("Ask", "שאלות").into()));
                if self.tab == Tab::Summary && tabs[0].0 != Tab::Summary {
                    self.tab = Tab::Notes;
                }
                if let Some(tab) = ui::tabs(ui, self.tab, &tabs) {
                    self.tab = tab;
                }
                ui.add_space(8.0);
                match self.tab {
                    Tab::Summary => changed |= self.summary_tab(ui, idx, true),
                    Tab::Notes => changed |= notes_tab(ui, &mut self.meetings[idx], false),
                    Tab::Transcript => changed |= self.transcript_page(ui, idx),
                    Tab::Ask => {
                        if self.ask_tab(ui, idx) {
                            action = Some("ask");
                        }
                    }
                }
            });
        });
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

    fn recording_row(&self, ui: &mut egui::Ui, action: &mut Option<&'static str>) {
        let Some(s) = &self.session else { return };
        ui::card(ui, ui::PANEL, 16, Margin::symmetric(16, 10), |ui| {
            ui::row(ui, 44.0, |ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                let (dot, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                ui::icon(ui.painter(), dot, Icon::Dot, ui::RED);
                ui::text(ui, &clock(s.elapsed().as_secs()), mono(16.0), ui::TEXT);
                let (rect, _) =
                    ui.allocate_exact_size(vec2(LEVELS as f32 * 6.0, 38.0), Sense::hover());
                ui::wave(
                    ui.painter(),
                    rect,
                    &self.wave_bars(s.levels().1.is_some()),
                    18.0,
                );
                if ui::button_with(
                    ui,
                    Some(Icon::Stop),
                    t("Stop recording", "עצירת ההקלטה"),
                    Kind::Chip,
                    true,
                    44.0,
                )
                .clicked()
                {
                    *action = Some("stop");
                }
                if s.levels().1.is_none() {
                    ui::name(
                        ui,
                        t(
                            "The other side isn't recorded. See Settings, Recording.",
                            "הצד השני לא מוקלט. אפשר לשנות בהגדרות, הקלטה.",
                        ),
                        font(14.0, Weight::Regular),
                        ui::WARN,
                    );
                }
            });
        });
    }

    /// The last levels, newest at the end, padded with silence.
    pub(super) fn wave_bars(&self, two_sides: bool) -> Vec<(f32, Option<f32>)> {
        let silent = (0.0, two_sides.then_some(0.0));
        let missing = LEVELS.saturating_sub(self.levels.len());
        std::iter::repeat_n(silent, missing)
            .chain(self.levels.iter().copied())
            .collect()
    }

    /// Where the AI that writes the summary runs.
    pub(super) fn written_with(&self) -> String {
        let (name, local) = settings::provider(&self.settings);
        if local {
            tr!(
                "Written on your computer, with {name}",
                "נכתב על המחשב שלך, עם {name}"
            )
        } else {
            tr!(
                "Your transcript and notes are sent to {name}",
                "התמליל וההערות נשלחים אל {name}"
            )
        }
    }

    pub(super) fn pending_line(&self, ui: &mut egui::Ui) {
        let pending = self.transcriber.pending();
        if pending > 0 {
            ui::help(
                ui,
                &tr!(
                    "Still transcribing: {pending} pieces of audio left",
                    "התמלול עוד רץ: נשארו {pending} קטעי שמע"
                ),
            );
        }
    }

    /// Which recurring meeting this is, and whether Google Drive has a copy. Returns true
    /// when something changed.
    fn filing_row(&mut self, ui: &mut egui::Ui, idx: usize) -> bool {
        let names = store::series_names(&self.meetings);
        let m = &mut self.meetings[idx];
        let mut changed = false;
        ui::wrapped(ui, 40.0, |ui| {
            let title = t("Recurring meeting", "פגישה חוזרת");
            ui::text(ui, title, font(15.0, Weight::Medium), ui::SOFT);
            if let Some(name) = &mut self.new_series {
                let hint = t("Name, such as Weekly sync", "שם, למשל פגישה שבועית");
                let r = ui::field(ui, name, hint, 240.0, false, false);
                if name.is_empty() && !r.has_focus() && !r.lost_focus() {
                    r.request_focus();
                }
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let typed = name.trim().to_string();
                let add = ui::button_with(
                    ui,
                    None,
                    t("Add", "הוספה"),
                    Kind::Outline,
                    !typed.is_empty(),
                    44.0,
                )
                .clicked();
                let cancel = ui::button(ui, t("Cancel", "ביטול"), Kind::Ghost).clicked();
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
                let none = t("None", "אין");
                let current = m.series.clone().unwrap_or_else(|| none.into());
                let r = ui::select(ui, title, &current, 220.0, 40.0, |ui| {
                    changed |= ui::pick(ui, &mut m.series, None, none);
                    for name in &names {
                        changed |= ui::pick(ui, &mut m.series, Some(name.clone()), name);
                    }
                    if ui::option(ui, t("New…", "חדשה…"), false) {
                        self.new_series = Some(String::new());
                    }
                });
                ui::tip(
                    r,
                    t(
                        "Meetings of the same series are kept in their own folder",
                        "פגישות מאותה סדרה נשמרות בתיקייה משלהן",
                    ),
                );
            }
            if self.account.is_some() {
                ui.add_space(12.0);
                let label = t("Save to Google Drive", "שמירה ב-Google Drive");
                let r = ui::checkbox(ui, &mut m.drive, label);
                changed |= ui::tip(
                    r,
                    t(
                        "The notes and transcript, never the audio",
                        "ההערות והתמליל, אף פעם לא ההקלטה",
                    ),
                )
                .changed();
                ui::text(ui, label, font(15.0, Weight::Regular), ui::TEXT);
                if self.uploading.as_ref() == Some(&m.id) {
                    ui.spinner();
                } else if m.drive && self.drive_error.is_some() {
                    ui::text(
                        ui,
                        t("will try again soon", "ננסה שוב בקרוב"),
                        font(14.0, Weight::Regular),
                        ui::WARN,
                    );
                }
            }
            if let Some(link) = &m.drive_link
                && small_button(ui, t("Open in Google Drive", "פתיחה ב-Google Drive")).clicked()
            {
                open_url(link);
            }
        });
        changed
    }

    /// The AI's summary. With `editable`, its text can be changed.
    pub(super) fn summary_tab(&mut self, ui: &mut egui::Ui, idx: usize, editable: bool) -> bool {
        let mut changed = false;
        let id = self.meetings[idx].id.clone();
        let mut again = false;
        let error = self.summary_errors.get(&id).cloned();
        let Some(text) = self.meetings[idx].enhanced.as_mut() else {
            scroll(ui, false, |ui| self.no_summary(ui, idx));
            return false;
        };
        scroll(ui, false, |ui| {
            if let Some(e) = &error {
                ui::para(ui, e, 14.0, ui::WARN);
                again = small_button(ui, t("Try again", "ניסיון נוסף")).clicked();
                ui.add_space(8.0);
            }
            if editable {
                let label = if self.edit_notes {
                    t("Done editing", "סיום עריכה")
                } else {
                    t("Edit", "עריכה")
                };
                if small_button(ui, label).clicked() {
                    self.edit_notes = !self.edit_notes;
                }
            }
            if editable && self.edit_notes {
                changed |= text_area(ui, text, "", 16.0, 18).changed();
            } else {
                changed |= crate::markdown::show(ui, text);
            }
        });
        if again {
            self.write_notes(&id);
        }
        changed
    }

    /// Why there is no summary, and the button that gets one.
    fn no_summary(&mut self, ui: &mut egui::Ui, idx: usize) {
        let m = &self.meetings[idx];
        let id = m.id.clone();
        if self.writing_notes.contains(&id) {
            ui::text(
                ui,
                t("Writing the summary…", "כותב את הסיכום…"),
                font(18.0, Weight::Medium),
                ui::TEXT,
            );
            ui::para(ui, &self.written_with(), 15.0, ui::MUTED);
            if self.settings.built_in_ai().is_some() {
                ui::para(
                    ui,
                    t(
                        "A long meeting can take a few minutes. You can keep working.",
                        "בפגישה ארוכה זה יכול לקחת כמה דקות. אפשר להמשיך לעבוד בינתיים.",
                    ),
                    15.0,
                    ui::MUTED,
                );
            }
            return;
        }
        let coming = self.summary_coming(m);
        if coming && self.missing_ai().is_none() {
            ui::text(
                ui,
                t("The summary is on its way", "הסיכום בדרך"),
                font(18.0, Weight::Medium),
                ui::TEXT,
            );
            let about = if self.session.is_some() {
                t(
                    "It will be written by itself when the current recording ends.",
                    "הוא ייכתב לבד כשההקלטה הנוכחית תסתיים.",
                )
            } else if self.transcriber.pending() > 0 {
                t(
                    "It will be written by itself when the transcript is finished.",
                    "הוא ייכתב לבד כשהתמלול יסתיים.",
                )
            } else {
                t(
                    "It will be written by itself after the ones before it.",
                    "הוא ייכתב לבד אחרי הסיכומים שלפניו.",
                )
            };
            ui::para(ui, about, 15.0, ui::MUTED);
            return;
        }
        if m.transcript.is_empty() && m.notes.trim().is_empty() && !coming {
            let text = if self.transcriber.pending() > 0 {
                t(
                    "The summary can be written once the transcript is finished.",
                    "אפשר לכתוב את הסיכום אחרי שהתמלול יסתיים.",
                )
            } else {
                t(
                    "There is no transcript and there are no notes to summarise. If the meeting was recorded, press Transcribe again.",
                    "אין תמליל ואין הערות לסכם. אם הפגישה הוקלטה, לוחצים על תמלול מחדש.",
                )
            };
            ui::para(ui, text, 16.0, ui::MUTED);
            return;
        }
        let error = self.summary_errors.get(&id).cloned();
        if let Some(e) = &error {
            ui::para(ui, e, 15.0, ui::WARN);
            ui.add_space(4.0);
        } else {
            ui::text(
                ui,
                t("No summary yet", "עוד אין סיכום"),
                font(18.0, Weight::Medium),
                ui::TEXT,
            );
        }
        if self.missing_ai().is_some() {
            self.ai_download_control(ui, Some(&id));
            return;
        }
        ui::para(ui, &self.written_with(), 15.0, ui::MUTED);
        ui.add_space(4.0);
        let label = if error.is_some() {
            t("Try again", "ניסיון נוסף")
        } else {
            write_label(false, false)
        };
        let ready = self.transcriber.pending() == 0;
        if ui::button_with(ui, None, label, Kind::Primary, ready, 44.0).clicked() {
            self.write_notes(&id);
        }
        if error.is_some() && self.settings.built_in_ai().is_none() {
            ui.add_space(12.0);
            ui::para(
                ui,
                t(
                    "Or use the AI built into Hed. It's free and runs on your computer, with nothing else to install.",
                    "אפשר גם להשתמש ב-AI המובנה ב-Hed. הוא בחינם ורץ על המחשב שלך, בלי להתקין שום דבר נוסף.",
                ),
                15.0,
                ui::SOFT,
            );
            let label = t("Use Hed's own AI", "מעבר ל-AI של Hed");
            if ui::button(ui, label, Kind::Outline).clicked() {
                self.set_up_ai(Some(&id));
            }
        }
    }

    /// The button that downloads the built-in AI, or how far the download is. With `write`,
    /// that meeting's summary is written when it's done.
    pub(super) fn ai_download_control(&mut self, ui: &mut egui::Ui, write: Option<&str>) {
        let Some(model) = self.missing_ai() else {
            return;
        };
        if let Some(d) = self.ai_download.as_ref().filter(|d| d.id == model.id) {
            let done = d.done;
            ui::progress(ui, done as f32 / model.bytes as f32);
            let gb = format!("{:.1}", done as f64 / 1e9);
            let size = model.size();
            ui::help(
                ui,
                &if done >= model.bytes {
                    t("Checking the download", "בודק את ההורדה").to_string()
                } else {
                    tr!(
                        "Downloading the AI: {gb} of {size}",
                        "מוריד את ה-AI: \u{2066}{gb}\u{2069} מתוך \u{2066}{size}\u{2069}"
                    )
                },
            );
            if let Some(id) = write {
                let coming = self.meeting(id).is_some_and(|m| self.summary_coming(m));
                if coming || self.write_after.contains(id) {
                    ui::help(
                        ui,
                        t(
                            "The summary will be written by itself when it's done.",
                            "הסיכום ייכתב לבד כשההורדה תסתיים.",
                        ),
                    );
                } else {
                    let label = t("Write the summary when it's done", "לכתוב את הסיכום כשתסתיים");
                    if ui::button(ui, label, Kind::Primary).clicked() {
                        self.write_after.insert(id.to_string());
                    }
                }
            }
            if ui::button(ui, t("Stop the download", "עצירת ההורדה"), Kind::Ghost).clicked() {
                self.stop_ai_download();
            }
            return;
        }
        if let Some(e) = &self.ai_error {
            ui::para(
                ui,
                &tr!(
                    "The download stopped: {e}. It will go on from the same place.",
                    "ההורדה נעצרה: {e}. היא תמשיך מאותו מקום."
                ),
                15.0,
                ui::WARN,
            );
        }
        ui::para(
            ui,
            &tr!(
                "Summaries are written by an AI on your computer. It's free, and it needs one download of {}.",
                "הסיכום נכתב על ידי AI שרץ על המחשב שלך. זה בחינם, וצריך הורדה אחת של \u{2066}{}\u{2069}.",
                model.size()
            ),
            15.0,
            ui::MUTED,
        );
        if write.is_some() && self.settings.automatic_summary_allowed() {
            ui::para(
                ui,
                t(
                    "After that, meetings are summarised by themselves when they end.",
                    "אחרי ההורדה, כל פגישה תסוכם לבד כשהיא מסתיימת.",
                ),
                15.0,
                ui::MUTED,
            );
        }
        ui.add_space(4.0);
        let label = if write.is_some() {
            t("Download and write the summary", "הורדה וכתיבת הסיכום")
        } else {
            t("Download the AI", "הורדת ה-AI")
        };
        let idle = self.ai_download.is_none();
        if ui::button_with(ui, None, label, Kind::Primary, idle, 44.0).clicked() {
            self.set_up_ai(write);
        }
    }

    /// The transcript, with what it takes to put it right. Returns true when it changed.
    fn transcript_page(&mut self, ui: &mut egui::Ui, idx: usize) -> bool {
        let id = self.meetings[idx].id.clone();
        if self.meetings[idx].transcript.is_empty() || self.transcribing.contains_key(&id) {
            transcript_tab(ui, &self.meetings[idx]);
            return false;
        }
        let mut fix = false;
        ui::row(ui, 48.0, |ui| {
            let label = t("Fix everywhere", "תיקון בכל מקום");
            let button = ui::button_width(ui.ctx(), None, label, Kind::Outline);
            let width = (ui.available_width() - button - 16.0) / 2.0;
            let hint = t("Written wrong", "מה נכתב לא נכון");
            ui::field(ui, &mut self.wrong, hint, width, false, false);
            let hint = t("What was said", "מה נאמר באמת");
            let r = ui::field(ui, &mut self.right, hint, width, false, false);
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let ready = Entry::new(&self.right, &self.wrong).is_some_and(|e| e.heard.is_some());
            let press = ui::button_with(ui, None, label, Kind::Outline, ready, 48.0).clicked();
            fix = ready && (press || enter);
        });
        ui::row(ui, 32.0, |ui| {
            let label = t(
                "Also fix it in future meetings",
                "לתקן כך גם בפגישות הבאות",
            );
            ui::checkbox(ui, &mut self.remember_fix, label);
            ui::text(ui, label, font(15.0, Weight::Regular), ui::SOFT);
        });
        ui.add_space(8.0);
        if fix {
            self.fix_word(&id);
        }
        let m = &mut self.meetings[idx];
        let (mut changed, mut open) = (false, self.edit_line);
        let lines: Vec<usize> = store::clean_transcript(&m.transcript)
            .into_iter()
            .filter_map(|s| m.transcript.iter().position(|o| std::ptr::eq(o, s)))
            .collect();
        scroll(ui, false, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for i in lines {
                let s = &mut m.transcript[i];
                let editing = self.edit_line == Some(i);
                let (who, color) = speaker_name(s.speaker);
                ui::row(ui, 32.0, |ui| {
                    ui::speaker_mark(ui, s.speaker == Speaker::Me);
                    ui::text(ui, who, font(14.0, Weight::Semi), color);
                    ui::text(ui, &store::fmt_ms(s.start_ms), mono(13.0), ui::MUTED);
                    ui.with_layout(ui::reading_end(), |ui| {
                        let label = if editing { t("Done", "סיום") } else { t("Edit", "עריכה") };
                        // Quiet, as there is one on every line.
                        let kind = if editing { Kind::Chip } else { Kind::Ghost };
                        if ui::button_with(ui, None, label, kind, true, 32.0).clicked() {
                            open = (!editing).then_some(i);
                        }
                    });
                });
                if editing {
                    let r = ui.push_id(i, |ui| text_area(ui, &mut s.text, "", 16.0, 1)).inner;
                    changed |= r.changed();
                } else {
                    bidi::label(ui, &s.text, font(16.0, Weight::Regular), ui::TEXT);
                }
                ui.add_space(16.0);
            }
        });
        self.edit_line = open;
        changed
    }

    /// Returns true when the person asked a question.
    fn ask_tab(&mut self, ui: &mut egui::Ui, idx: usize) -> bool {
        let m = &self.meetings[idx];
        let busy = self.asking.contains(&m.id);
        let mut asked = false;
        ui::row(ui, 48.0, |ui| {
            let hint = t(
                "Ask about this meeting: what did we decide about the budget?",
                "שאלה על הפגישה: מה החלטנו לגבי התקציב?",
            );
            let label = t("Ask", "שאלה");
            let width =
                ui.available_width() - ui::button_width(ui.ctx(), None, label, Kind::Primary) - 8.0;
            let r = ui::field(ui, &mut self.question, hint, width, false, false);
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let press = ui::button_with(ui, None, label, Kind::Primary, !busy, 48.0).clicked();
            asked = (press || enter) && !busy;
        });
        if busy {
            ui::help(ui, t("Looking in the transcript", "מחפש בתמליל"));
        }
        ui.add_space(8.0);
        scroll(ui, false, |ui| {
            for (q, a) in m.qa.iter().rev() {
                bidi::label(ui, q, font(16.0, Weight::Semi), ui::TEXT);
                bidi::label(ui, a, font(16.0, Weight::Regular), ui::BODY);
                ui.add_space(16.0);
            }
        });
        asked
    }
}

pub(super) fn clock(secs: u64) -> String {
    store::fmt_ms(secs * 1000)
}

pub(super) fn write_label(writing: bool, written: bool) -> &'static str {
    match (writing, written) {
        (true, _) => t("Writing summary", "כותב סיכום"),
        (false, true) => t("Write it again", "כתיבה מחדש"),
        (false, false) => t("Write notes with AI", "כתיבת סיכום עם AI"),
    }
}

pub(super) fn meeting_tabs(recording: bool) -> Vec<(Tab, String)> {
    let mut tabs = Vec::new();
    if !recording {
        tabs.push((Tab::Summary, t("Summary", "סיכום").into()));
    }
    tabs.push((Tab::Notes, t("My notes", "ההערות שלי").into()));
    tabs.push((Tab::Transcript, t("Transcript", "תמליל").into()));
    tabs
}

pub(super) fn small_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    ui::button_with(ui, None, label, Kind::Chip, true, 32.0)
}

fn wide_button(
    ui: &mut egui::Ui,
    width: f32,
    mark: Option<Icon>,
    label: &str,
    kind: Kind,
) -> egui::Response {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 48.0), Sense::hover());
    let id = ui.next_auto_id().with("wide");
    ui::button_at(ui, rect, id, mark, label, kind, true)
}

/// The dictation shortcut as keys on a keyboard.
pub(super) fn shortcut_keys(ui: &mut egui::Ui) {
    let keys = dictation::KEYS;
    let face = mono(14.0);
    let widths: Vec<f32> = keys
        .iter()
        .map(|k| bidi::measure(ui.ctx(), k, &face) + 20.0)
        .collect();
    let size = vec2(widths.iter().sum::<f32>() + 12.0, 34.0);
    // Keys are pressed and read left to right in Hebrew too.
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let mut x = area.left();
    for (key, width) in keys.iter().zip(widths) {
        let rect = egui::Rect::from_min_size(egui::pos2(x, area.top()), vec2(width, 34.0));
        let edge = egui::Stroke::new(1.0, ui::FIELD);
        ui.painter()
            .rect(rect, 7.0, ui::RAISED, edge, egui::StrokeKind::Inside);
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            key,
            face.clone(),
            ui::TEXT,
        );
        x += width + 6.0;
    }
}

/// A scrolling page of at most `width`.
pub(super) fn page(ui: &mut egui::Ui, width: f32, add: impl FnOnce(&mut egui::Ui)) {
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let side = if ui.available_width() < 700.0 { 20 } else { 48 };
            egui::Frame::new()
                .inner_margin(Margin {
                    left: side,
                    right: side,
                    top: 32,
                    bottom: 56,
                })
                .show(ui, |ui| {
                    ui.with_layout(ui::stacked(), |ui| {
                        let size = vec2(ui.available_width().min(width), 0.0);
                        ui.allocate_ui_with_layout(size, ui::stacked(), |ui| {
                            ui.set_width(size.x);
                            add(ui);
                        });
                    });
                });
        });
}

fn scroll(ui: &mut egui::Ui, follow: bool, add: impl FnOnce(&mut egui::Ui)) {
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .stick_to_bottom(follow)
        .show(ui, |ui| {
            ui.with_layout(ui::stacked(), add);
        });
}

fn title_field(ui: &mut egui::Ui, title: &mut String) -> bool {
    let face = font(28.0, Weight::Semi);
    let mut lay = bidi::layouter(face.clone(), None);
    let align = bidi::field_align(title);
    let edit = egui::TextEdit::singleline(title)
        .font(face)
        .align(align)
        .layouter(&mut lay)
        .frame(egui::Frame::NONE)
        .margin(Margin::ZERO)
        .desired_width(f32::INFINITY);
    ui.add(edit).changed()
}

fn text_area(
    ui: &mut egui::Ui,
    text: &mut String,
    hint: &str,
    size: f32,
    rows: usize,
) -> egui::Response {
    let face = font(size, Weight::Regular);
    let mut lay = bidi::layouter(face.clone(), Some((size * 1.75).round()));
    let align = bidi::field_align(text);
    if text.is_empty() {
        let mut over = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(ui.available_rect_before_wrap())
                .layout(ui::stacked()),
        );
        ui::para(&mut over, hint, size, ui::MUTED);
    }
    let edit = egui::TextEdit::multiline(text)
        // Stays the same field when the hint goes away.
        .id(ui.scope_id().with("text area"))
        .font(face)
        .align(align)
        .layouter(&mut lay)
        .frame(egui::Frame::NONE)
        .margin(Margin::ZERO)
        .desired_width(f32::INFINITY)
        .desired_rows(rows);
    ui.add(edit)
}

/// With `focus`, typing goes to the notes right away.
pub(super) fn notes_tab(ui: &mut egui::Ui, m: &mut Meeting, focus: bool) -> bool {
    let mut changed = false;
    scroll(ui, false, |ui| {
        let hint = t(
            "Type notes as you listen. A few words per point is enough, Hed fills in the rest from the transcript.",
            "כתוב תוך כדי הקשבה. כמה מילים לכל נקודה מספיקות, Hed ישלים את השאר מהתמליל.",
        );
        let r = text_area(ui, &mut m.notes, hint, 18.0, 10);
        if focus {
            r.request_focus();
        }
        changed = r.changed();
    });
    changed
}

pub(super) fn speaker_name(speaker: Speaker) -> (&'static str, egui::Color32) {
    match speaker {
        Speaker::Me => (t("Me", "אני"), ui::ACCENT),
        Speaker::Them => (t("Them", "הצד השני"), ui::OTHER),
    }
}

pub(super) fn transcript_tab(ui: &mut egui::Ui, m: &Meeting) {
    if m.transcript.is_empty() {
        ui::para(
            ui,
            t(
                "The transcript appears here a few seconds after people speak.",
                "התמליל מופיע כאן כמה שניות אחרי שמדברים.",
            ),
            16.0,
            ui::MUTED,
        );
        return;
    }
    scroll(ui, true, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for s in store::clean_transcript(&m.transcript) {
            let (who, color) = speaker_name(s.speaker);
            ui::row(ui, 24.0, |ui| {
                ui::speaker_mark(ui, s.speaker == Speaker::Me);
                ui::text(ui, who, font(14.0, Weight::Semi), color);
                ui::text(ui, &store::fmt_ms(s.start_ms), mono(13.0), ui::MUTED);
            });
            bidi::label(ui, &s.text, font(16.0, Weight::Regular), ui::TEXT);
            ui.add_space(16.0);
        }
    });
}
