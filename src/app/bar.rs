//! The small window that stays over other apps: a bar with what Hed is doing now, and a
//! panel above it for the notes.

use egui::{
    Color32, Margin, Pos2, Rect, Sense, Stroke, StrokeKind, UiBuilder, Vec2, ViewportCommand,
    ViewportId, pos2, vec2,
};

use super::window::{
    LEVELS, clock, meeting_tabs, notes_tab, speaker_name, transcript_tab, write_label,
};
use super::*;
use crate::store::Speaker;
use crate::ui::{self, Icon, Kind, Weight, font, mono};
use crate::{bidi, focus};

/// Clear space around the window's content, for its shadow.
const AROUND: f32 = 18.0;
const HEIGHT: f32 = 60.0;
const PADDING: f32 = 8.0;
const GAP: f32 = 8.0;
const PANEL: Vec2 = vec2(480.0, 600.0);
const PANEL_GAP: f32 = 12.0;
/// The longest a text in the bar gets.
const TEXT_WIDTH: f32 = 300.0;
/// How long the bar stays after a meeting when Hed's own window is behind others.
const STAYS: Duration = Duration::from_secs(90);

pub struct Bar {
    pub shown: bool,
    /// The panel is open.
    open: bool,
    pub tab: Tab,
    /// Start typing in the notes as soon as they show.
    focus_notes: bool,
    /// The meeting that just ended, and when.
    ended: Option<(String, Instant)>,
    /// Where the person wants the bottom centre of the bar on the screen, once known.
    anchor: Option<Pos2>,
    /// The place and size the window was opened with.
    opened: Rect,
    /// The place and size it was last given, for what content, and when.
    placed: Rect,
    placed_for: (f32, bool),
    placed_at: Instant,
    /// How far from the window's left edge the middle of the bar is.
    middle: f32,
    remembered: Instant,
}

impl Default for Bar {
    fn default() -> Self {
        Self {
            shown: false,
            open: false,
            tab: Tab::Notes,
            focus_notes: false,
            ended: None,
            anchor: None,
            opened: Rect::ZERO,
            placed: Rect::ZERO,
            placed_for: (0.0, false),
            middle: 0.0,
            placed_at: Instant::now(),
            remembered: Instant::now(),
        }
    }
}

impl Bar {
    pub fn started(&mut self) {
        self.ended = None;
        self.tab = Tab::Notes;
    }

    /// Opens the notes, where the summary can be written.
    pub fn ended(&mut self, id: String) {
        self.ended = Some((id, Instant::now()));
        self.open = true;
    }
}

/// What the bar is about, most urgent first.
#[derive(Clone, Copy, PartialEq)]
pub enum BarState {
    Popup(Popup),
    Dictation,
    Recording,
    Error,
    Ended,
    Idle,
}

#[derive(Clone, Copy, PartialEq)]
enum Do {
    OpenHed,
    Dictate,
    New,
    Notes,
    Stop,
    Yes,
    No,
    Dismiss,
}

enum Item {
    Dot,
    Logo,
    Time(String),
    /// With both sides, or only mine.
    Wave(bool),
    Text {
        main: String,
        about: String,
        color: Color32,
    },
    Button(Do, Option<Icon>, &'static str, Kind),
    /// A round button, filled or not.
    Round(Do, Icon, &'static str, Option<Color32>),
}

impl Item {
    fn width(&self, ctx: &egui::Context) -> f32 {
        match self {
            Item::Dot => 10.0,
            Item::Logo => 28.0,
            // Digits are equally wide, so the bar doesn't twitch every second.
            Item::Time(time) => bidi::measure(ctx, time, &mono(15.0)),
            Item::Wave(_) => LEVELS as f32 * 6.0 - 3.0,
            Item::Text { main, about, .. } => {
                let main = bidi::measure(ctx, main, &font(15.0, Weight::Medium));
                main.max(bidi::measure(ctx, about, &font(13.0, Weight::Regular)))
                    .min(TEXT_WIDTH)
                    + 16.0
            }
            Item::Button(_, mark, label, kind) => ui::button_width(ctx, *mark, label, *kind),
            Item::Round(..) => 44.0,
        }
    }
}

impl HedApp {
    /// What the small window should show, if it should be on the screen now.
    pub(super) fn bar_state(&mut self, ctx: &egui::Context) -> Option<BarState> {
        let (minimised, focused) = ctx.input(|i| {
            (
                i.viewport().minimized == Some(true),
                i.viewport().focused != Some(false),
            )
        });
        let in_front = focused && !minimised;
        if in_front {
            // Its notes are on the main window now.
            self.bar.ended = None;
        }
        if self.session.is_none() && self.bar.ended.is_none() {
            self.bar.open = false;
        }
        let state = if let Some(popup) = self.popup {
            return Some(BarState::Popup(popup));
        } else if self.dictation_state != DictationState::Idle {
            return Some(BarState::Dictation);
        } else if self.session.is_some() {
            BarState::Recording
        } else if self.error.is_some() && !self.bar.open {
            BarState::Error
        } else if self.bar.ended.is_some() {
            BarState::Ended
        } else {
            BarState::Idle
        };
        let recent = self
            .bar
            .ended
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed() < STAYS);
        let busy = self.session.is_some() || self.bar.open || recent;
        (minimised || (!in_front && busy)).then_some(state)
    }

    fn bar_items(&self, state: BarState) -> Vec<Item> {
        let line = |text: &str| Item::Text {
            main: text.into(),
            about: String::new(),
            color: ui::TEXT,
        };
        let new = Item::Button(
            Do::New,
            Some(Icon::Dot),
            t("New meeting", "פגישה חדשה"),
            Kind::Chip,
        );
        let notes = || {
            Item::Button(
                Do::Notes,
                Some(Icon::Notes),
                t("Notes", "הערות"),
                Kind::Chip,
            )
        };
        let stop = || {
            Item::Round(
                Do::Stop,
                Icon::Stop,
                t("Stop recording", "עצירת ההקלטה"),
                Some(ui::RED),
            )
        };
        let elapsed = || clock(self.session.as_ref().map_or(0, |s| s.elapsed().as_secs()));
        match state {
            BarState::Popup(popup) => self.popup_items(popup, elapsed(), stop()),
            BarState::Dictation => match &self.dictation_state {
                DictationState::Listening => vec![
                    Item::Wave(false),
                    line(t("Listening", "מקשיב")),
                    Item::Round(
                        Do::Dictate,
                        Icon::Check,
                        t("Finish and paste", "סיום והדבקה"),
                        Some(ui::BLUE),
                    ),
                ],
                DictationState::Failed(e) => {
                    vec![
                        Item::Logo,
                        Item::Text {
                            main: e.clone(),
                            about: String::new(),
                            color: ui::ORANGE,
                        },
                    ]
                }
                DictationState::Pasted(_) => {
                    vec![Item::Logo, line(t("Text pasted", "הטקסט הודבק"))]
                }
                _ => vec![Item::Logo, line(t("Transcribing", "מתמלל"))],
            },
            BarState::Recording => {
                let both = self
                    .session
                    .as_ref()
                    .is_some_and(|s| s.levels().1.is_some());
                vec![
                    Item::Dot,
                    Item::Time(elapsed()),
                    Item::Wave(both),
                    notes(),
                    stop(),
                ]
            }
            BarState::Error => {
                let main = self.error.clone().unwrap_or_default();
                vec![
                    Item::Logo,
                    Item::Text {
                        main,
                        about: String::new(),
                        color: ui::ORANGE,
                    },
                    Item::Button(Do::OpenHed, None, t("Open Hed", "פתיחת Hed"), Kind::Chip),
                    Item::Button(Do::Dismiss, None, t("Dismiss", "סגירה"), Kind::Ghost),
                ]
            }
            BarState::Ended => {
                let meeting = self.bar.ended.as_ref().and_then(|(id, _)| self.meeting(id));
                vec![
                    Item::Logo,
                    Item::Time(clock(meeting.map_or(0, |m| m.duration_secs))),
                    notes(),
                    new,
                ]
            }
            BarState::Idle => {
                let mut items = vec![Item::Logo];
                if self.settings.dictation_enabled
                    && self.dictation_note.is_none()
                    && focus::supported()
                {
                    items.push(Item::Round(
                        Do::Dictate,
                        Icon::Mic,
                        t("Dictate", "הכתבה"),
                        None,
                    ));
                }
                items.push(new);
                items
            }
        }
    }

    fn popup_items(&self, popup: Popup, elapsed: String, stop: Item) -> Vec<Item> {
        let name = match &self.call {
            Some(Call {
                app,
                title: Some(title),
                ..
            }) => format!("{app}: {title}"),
            Some(call) => call.app.clone(),
            None => String::new(),
        };
        let text = |main: &str, about: String| Item::Text {
            main: main.into(),
            about,
            color: ui::TEXT,
        };
        match popup {
            Popup::Ask => {
                let main = if self.call.as_ref().is_some_and(|c| c.certain) {
                    t("Record this meeting?", "להקליט את הפגישה?")
                } else {
                    t("On a call? Record it?", "יש שיחה? להקליט אותה?")
                };
                let about = if name.is_empty() {
                    t(
                        "Tell the others that you're recording",
                        "כדאי לומר לאחרים שמקליטים",
                    )
                    .into()
                } else {
                    name
                };
                vec![
                    Item::Logo,
                    text(main, about),
                    Item::Button(Do::Yes, Some(Icon::Dot), t("Record", "הקלטה"), Kind::Chip),
                    Item::Button(Do::No, None, t("Not now", "לא עכשיו"), Kind::Ghost),
                ]
            }
            Popup::Started(_) => vec![
                Item::Dot,
                Item::Time(elapsed),
                text(
                    t("Recording this meeting", "הפגישה מוקלטת"),
                    t(
                        "Tell the others that you're recording",
                        "כדאי לומר לאחרים שמקליטים",
                    )
                    .into(),
                ),
                Item::Button(Do::No, None, t("OK", "אישור"), Kind::Ghost),
                stop,
            ],
            Popup::Ended(at) => {
                let about = match at {
                    Some(at) => {
                        let left = at.saturating_duration_since(Instant::now()).as_secs();
                        tr!(
                            "Recording stops in {left} s",
                            "ההקלטה תיעצר בעוד {left} שניות"
                        )
                    }
                    None => t("Hed is still recording", "Hed עדיין מקליט").into(),
                };
                vec![
                    Item::Logo,
                    text(
                        t(
                            "The call ended. Stop recording?",
                            "השיחה הסתיימה. לעצור את ההקלטה?",
                        ),
                        about,
                    ),
                    Item::Button(Do::Yes, Some(Icon::Stop), t("Stop", "עצירה"), Kind::Chip),
                    Item::Button(
                        Do::No,
                        None,
                        t("Keep recording", "להמשיך להקליט"),
                        Kind::Ghost,
                    ),
                ]
            }
        }
    }

    pub(super) fn show_bar(&mut self, ctx: &egui::Context) {
        let Some(state) = self.bar_state(ctx) else {
            self.bar.shown = false;
            return;
        };
        if self.bar.remembered.elapsed() > Duration::from_millis(300) {
            self.bar.remembered = Instant::now();
            focus::remember();
        }
        let items = self.bar_items(state);
        let widths: Vec<f32> = items.iter().map(|item| item.width(ctx)).collect();
        let bar = widths.iter().sum::<f32>() + 28.0 + GAP * items.len() as f32 + 2.0 * PADDING;
        let bar = bar.ceil();
        let screen = ctx
            .input(|i| i.viewport().monitor_size)
            .filter(|s| s.x > 0.0 && s.y > 0.0);
        let anchor = self.bar.anchor.unwrap_or_else(|| {
            let screen = screen.unwrap_or(vec2(1280.0, 800.0));
            // Above the Dock or the taskbar.
            let up = if cfg!(target_os = "macos") {
                96.0
            } else {
                64.0
            };
            pos2((screen.x / 2.0).round(), screen.y - up)
        });
        self.bar.anchor = Some(anchor);
        // Only new content moves the window, never the person's own dragging.
        let content = (bar, self.bar.open);
        if !self.bar.shown || self.bar.placed_for != content {
            let (place, middle) = window_place(anchor, bar, self.bar.open, screen);
            if self.bar.shown {
                let id = bar_id();
                ctx.send_viewport_cmd_to(id, ViewportCommand::InnerSize(place.size()));
                ctx.send_viewport_cmd_to(id, ViewportCommand::OuterPosition(place.min));
            } else {
                self.bar.opened = place;
            }
            self.bar.shown = true;
            self.bar.placed = place;
            self.bar.placed_for = content;
            self.bar.placed_at = Instant::now();
            self.bar.middle = middle;
        }
        // The builder stays the same while the window is open: later moves are commands, so
        // they never fight with the person dragging it.
        let builder = egui::ViewportBuilder::default()
            .with_title(t("Hed: small window", "Hed: החלון הקטן"))
            .with_position(self.bar.opened.min)
            .with_inner_size(self.bar.opened.size())
            .with_resizable(false)
            .with_decorations(false)
            .with_transparent(true)
            .with_has_shadow(false)
            .with_taskbar(false)
            .with_active(false)
            .with_always_on_top();
        ctx.show_viewport_immediate(bar_id(), builder, |ui, _| {
            self.bar_window(ui, &items, &widths, bar);
        });
    }

    fn bar_window(&mut self, ui: &mut egui::Ui, items: &[Item], widths: &[f32], bar: f32) {
        self.follow_window(ui.ctx());
        // Where the bar is inside the window, which may still be on its way to its new size.
        let area = ui.ctx().content_rect();
        let bottom = area.bottom() - AROUND;
        let settled = (area.width() - self.bar.placed.width()).abs() < 2.0;
        let centre = if settled {
            area.left() + self.bar.middle
        } else {
            area.center().x
        };
        let rect = Rect::from_min_max(
            pos2(centre - bar / 2.0, bottom - HEIGHT),
            pos2(centre + bar / 2.0, bottom),
        );
        shape(ui, rect, 30.0, ui::BG);
        let mut wanted = None;
        let inner = rect.shrink(PADDING);
        let mut from = 0.0;
        let mut next = |width: f32| {
            let x = if lang::rtl() {
                inner.right() - from - width
            } else {
                inner.left() + from
            };
            from += width + GAP;
            Rect::from_min_size(pos2(x, inner.top()), vec2(width, inner.height()))
        };
        grip(ui, next(28.0));
        for (i, (item, width)) in items.iter().zip(widths).enumerate() {
            let rect = next(*width);
            if let Some(action) = self.bar_item(ui, item, rect, i) {
                wanted = Some(action);
            }
        }
        // The panel appears once the window has grown for it.
        if self.bar.open && area.height() > PANEL.y {
            let left = area.center().x - PANEL.x / 2.0;
            let min = pos2(left, rect.top() - PANEL_GAP - PANEL.y);
            self.bar_panel(ui, Rect::from_min_size(min, PANEL));
        }
        if let Some(action) = wanted {
            self.bar_do(ui.ctx(), action);
        }
    }

    /// Notices when the person moved the window.
    fn follow_window(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.viewport().outer_rect);
        if self.bar.placed_at.elapsed() < Duration::from_millis(500) {
            return;
        }
        if let Some(now) = now
            && (now.min - self.bar.placed.min).length() > 1.0
        {
            self.bar.placed = Rect::from_min_size(now.min, self.bar.placed.size());
            let bottom = self.bar.placed.bottom() - AROUND;
            self.bar.anchor = Some(pos2(now.left() + self.bar.middle, bottom));
        }
    }

    fn bar_item(&self, ui: &mut egui::Ui, item: &Item, rect: Rect, i: usize) -> Option<Do> {
        let id = ui.scope_id().with(("bar item", i));
        let line = |text: &str, face: egui::FontId, color: Color32, y: f32| {
            let shown = bidi::fit(ui.ctx(), text, &face, rect.width() - 16.0);
            let galley = bidi::line(ui.ctx(), &shown, face, color, Some(lang::rtl()));
            let x = if lang::rtl() {
                rect.right() - 8.0 - galley.size().x
            } else {
                rect.left() + 8.0
            };
            ui.painter()
                .galley(pos2(x, y - galley.size().y / 2.0), galley, color);
        };
        match item {
            Item::Dot => ui::icon(ui.painter(), rect, Icon::Dot, ui::RED),
            Item::Logo => {
                let mark = Rect::from_center_size(rect.center(), Vec2::splat(28.0));
                let r = ui
                    .interact(rect, id, Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Hed"));
                ui::logo(ui.painter(), mark);
                if ui::tip(r, t("Open Hed", "פתיחת Hed")).clicked() {
                    return Some(Do::OpenHed);
                }
            }
            Item::Time(time) => {
                let galley = bidi::line(ui.ctx(), time, mono(15.0), ui::TEXT, None);
                ui.painter()
                    .galley(rect.center() - galley.size() / 2.0, galley, ui::TEXT);
            }
            Item::Wave(both) => ui::wave(ui.painter(), rect, &self.wave_bars(*both), 18.0),
            Item::Text { main, about, color } if about.is_empty() => {
                line(main, font(15.0, Weight::Medium), *color, rect.center().y);
            }
            Item::Text { main, about, color } => {
                line(
                    main,
                    font(15.0, Weight::Medium),
                    *color,
                    rect.center().y - 9.0,
                );
                line(
                    about,
                    font(13.0, Weight::Regular),
                    ui::MUTED,
                    rect.center().y + 11.0,
                );
            }
            Item::Button(action, mark, label, kind) => {
                return ui::button_at(ui, rect, id, *mark, label, *kind, true)
                    .clicked()
                    .then_some(*action);
            }
            Item::Round(action, mark, label, fill) => {
                let color = if fill.is_some() { ui::BG } else { ui::TEXT };
                let r = ui::icon_button_at(
                    ui,
                    rect,
                    id,
                    *mark,
                    label,
                    fill.unwrap_or(Color32::TRANSPARENT),
                    color,
                );
                return r.clicked().then_some(*action);
            }
        }
        None
    }

    fn bar_do(&mut self, ctx: &egui::Context, action: Do) {
        match action {
            Do::OpenHed => show_hed(ctx),
            Do::Dictate => {
                self.dictation.press();
                focus::give_back();
            }
            Do::New => {
                self.error = None;
                self.start_meeting();
            }
            Do::Notes => {
                self.bar.open = !self.bar.open;
                self.bar.focus_notes = self.bar.open;
            }
            Do::Stop => self.stop_meeting(),
            Do::Yes if self.popup == Some(Popup::Ask) => {
                self.start_meeting();
                if self.session.is_some() {
                    // Shows the reminder to tell the others.
                    self.popup = Some(Popup::Started(Instant::now() + Duration::from_secs(8)));
                }
            }
            Do::Yes => self.stop_meeting(),
            Do::No => self.popup = None,
            Do::Dismiss => self.error = None,
        }
    }

    fn bar_panel(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let recording = self.session.as_ref().map(|s| s.meeting_id.clone());
        let live = recording.is_some();
        let id = recording.or_else(|| self.bar.ended.as_ref().map(|(id, _)| id.clone()));
        let Some(idx) = id
            .as_ref()
            .and_then(|id| self.meetings.iter().position(|m| &m.id == id))
        else {
            self.bar.open = false;
            return;
        };
        let id = self.meetings[idx].id.clone();
        shape(ui, rect, 22.0, ui::PANEL);
        let part = |ui: &mut egui::Ui, name: &str, rect: Rect| {
            let mut child = ui.new_child(
                UiBuilder::new()
                    .id_salt(name)
                    .max_rect(rect)
                    .layout(ui::stacked()),
            );
            child.set_clip_rect(rect.intersect(ui.clip_rect()));
            child
        };
        let strip = |from: f32, to: f32, side: f32| {
            Rect::from_min_max(
                pos2(rect.left() + side, rect.top() + from),
                pos2(rect.right() - side, rect.top() + to),
            )
        };

        let mut head = part(ui, "head", strip(12.0, 70.0, 20.0));
        ui::row(&mut head, 56.0, |ui| {
            ui.with_layout(ui::reading_end(), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if ui::icon_button(ui, Icon::Down, t("Close the notes", "סגירת ההערות")).clicked()
                {
                    self.bar.open = false;
                }
                if ui::icon_button(ui, Icon::Sliders, t("Settings", "הגדרות")).clicked() {
                    self.open_settings();
                    show_hed(ui.ctx());
                }
                let size = vec2(ui.available_width(), 50.0);
                ui.allocate_ui_with_layout(size, ui::stacked(), |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui::name(
                        ui,
                        &self.meetings[idx].title,
                        font(20.0, Weight::Semi),
                        ui::TEXT,
                    );
                    let about = if live {
                        t(
                            "Recording and transcribing on your computer",
                            "מקליט ומתמלל על המחשב שלך",
                        )
                    } else {
                        t(
                            "Recording saved on your computer",
                            "ההקלטה נשמרה על המחשב שלך",
                        )
                    };
                    ui::help(ui, about);
                });
            });
        });

        let tabs = meeting_tabs(self.session.as_ref().is_some_and(|s| s.meeting_id == id));
        if !tabs.iter().any(|(tab, _)| *tab == self.bar.tab) {
            self.bar.tab = Tab::Notes;
        }
        let mut top = part(ui, "tabs", strip(72.0, 117.0, 12.0));
        if let Some(tab) = ui::tabs(&mut top, self.bar.tab, &tabs) {
            self.bar.tab = tab;
        }
        ui.painter().hline(
            rect.shrink2(vec2(1.0, 0.0)).x_range(),
            rect.top() + 116.0,
            Stroke::new(1.0, ui::LINE),
        );

        let mut end = rect.height();
        if live {
            if self.bar.tab == Tab::Notes
                && let Some(last) = self.meetings[idx]
                    .transcript
                    .iter()
                    .rev()
                    .find(|s| s.speaker == Speaker::Them)
            {
                let text = last.text.clone();
                end -= 80.0;
                let mut said = part(ui, "said", strip(end, end + 68.0, 12.0));
                ui::card(&mut said, ui::RAISED, 12, Margin::symmetric(16, 10), |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let (who, color) = speaker_name(Speaker::Them);
                    ui::row(ui, 22.0, |ui| {
                        ui::speaker_mark(ui, false);
                        ui::text(ui, who, font(14.0, Weight::Semi), color);
                    });
                    ui::name(ui, &text, font(15.0, Weight::Regular), ui::BODY);
                });
            }
        } else {
            end -= 73.0;
            let y = rect.top() + end;
            ui.painter().hline(
                rect.shrink2(vec2(1.0, 0.0)).x_range(),
                y,
                Stroke::new(1.0, ui::LINE),
            );
            let mut foot = part(ui, "foot", strip(end + 12.0, end + 61.0, 12.0));
            ui::row(&mut foot, 48.0, |ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                let writing = self.writing_notes.contains(&id);
                let written = self.meetings[idx].enhanced.is_some();
                let pending = self.transcriber.pending();
                let kind = if written {
                    Kind::Outline
                } else {
                    Kind::Primary
                };
                // Writing before the transcript is finished would leave out the end of the talk.
                let ready = !writing && pending == 0;
                // An empty summary tab has this button itself.
                if (written || self.bar.tab != Tab::Summary)
                    && ui::button_with(ui, None, write_label(writing, written), kind, ready, 48.0)
                        .clicked()
                {
                    self.write_notes(&id);
                }
                let about = if pending > 0 {
                    t("Finishing the transcript", "משלים את התמליל").to_string()
                } else {
                    self.written_with()
                };
                ui::name(ui, &about, font(14.0, Weight::Regular), ui::MUTED);
            });
        }
        if self.error.is_some() {
            end -= 72.0;
            let mut note = part(ui, "error", strip(end, end + 68.0, 20.0));
            egui::ScrollArea::vertical().show(&mut note, |ui| self.message(ui));
        }

        let mut body = part(ui, "body", strip(132.0, end - 8.0, 20.0));
        let changed = match self.bar.tab {
            Tab::Summary => self.summary_tab(&mut body, idx, false),
            Tab::Transcript => {
                transcript_tab(&mut body, &self.meetings[idx]);
                false
            }
            _ => notes_tab(
                &mut body,
                &mut self.meetings[idx],
                std::mem::take(&mut self.bar.focus_notes),
            ),
        };
        if changed {
            self.dirty.insert(id);
        }
    }
}

fn bar_id() -> ViewportId {
    ViewportId::from_hash_of("bar")
}

/// Where the window goes so that the bar's bottom centre is at `anchor`, and how far from
/// its left edge that centre is. Near the edges of the screen it moves in to stay visible.
fn window_place(anchor: Pos2, bar: f32, open: bool, screen: Option<Vec2>) -> (Rect, f32) {
    let width = if open { bar.max(PANEL.x) } else { bar };
    let height = if open {
        HEIGHT + PANEL_GAP + PANEL.y
    } else {
        HEIGHT
    };
    // Another screen has places outside this one; there the person's choice stands.
    let screen = screen.filter(|s| Rect::from_min_size(Pos2::ZERO, *s).contains(anchor));
    let keep = |middle: f32, width: f32, full: f32| {
        let half = width / 2.0 + 8.0;
        middle.clamp(half, (full - half).max(half))
    };
    let (centre, middle, bottom) = match screen {
        Some(screen) => {
            let bottom = anchor.y.clamp((height + 8.0).min(screen.y), screen.y);
            (
                keep(anchor.x, bar, screen.x),
                keep(anchor.x, width, screen.x),
                bottom,
            )
        }
        None => (anchor.x, anchor.x, anchor.y),
    };
    let min = (pos2(middle - width / 2.0, bottom - height) - Vec2::splat(AROUND)).round();
    let rect = Rect::from_min_size(min, vec2(width, height) + Vec2::splat(2.0 * AROUND));
    (rect, centre - min.x)
}

fn show_hed(ctx: &egui::Context) {
    ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Minimized(false));
    ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Focus);
}

/// A rounded surface with a shadow and a thin edge.
fn shape(ui: &egui::Ui, rect: Rect, radius: f32, fill: Color32) {
    let shadow = egui::Shadow {
        offset: [0, 4],
        blur: 14,
        spread: 0,
        color: Color32::from_black_alpha(90),
    };
    ui.painter().add(shadow.as_shape(rect, radius));
    ui.painter().rect(
        rect,
        radius,
        fill,
        Stroke::new(1.0, ui::EDGE),
        StrokeKind::Inside,
    );
}

/// Six dots to move the window by.
fn grip(ui: &egui::Ui, rect: Rect) {
    let r = ui
        .interact(rect, ui.scope_id().with("grip"), Sense::drag())
        .on_hover_cursor(egui::CursorIcon::Grab);
    for x in [-3.5, 3.5] {
        for y in [-6.5, 0.0, 6.5] {
            ui.painter()
                .circle_filled(rect.center() + vec2(x, y), 1.6, ui::GRIP);
        }
    }
    // The system moves the window, but only once the press has given it the keyboard.
    let asked = r.id.with("asked");
    if !r.is_pointer_button_down_on() {
        ui.data_mut(|d| d.remove::<bool>(asked));
    } else if ui.input(|i| i.viewport().focused != Some(false))
        && !ui.data(|d| d.get_temp(asked).unwrap_or(false))
    {
        ui.data_mut(|d| d.insert_temp(asked, true));
        ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
    }
    ui::tip(r, t("Move the window", "הזזת החלון"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_stays_put_when_the_panel_opens() {
        let screen = vec2(1280.0, 800.0);
        for x in [640.0, 170.0, 1100.0] {
            let anchor = pos2(x, 736.0);
            let (closed, before) = window_place(anchor, 300.0, false, Some(screen));
            let (open, after) = window_place(anchor, 300.0, true, Some(screen));
            assert_eq!(closed.bottom(), open.bottom());
            assert_eq!((closed.left() + before).round(), x);
            assert_eq!((open.left() + after).round(), x);
            assert!(
                open.left() + AROUND >= 7.0 && open.right() - AROUND <= screen.x - 7.0,
                "{x}"
            );
            // The bar fits inside the open window.
            assert!(
                after - 150.0 >= AROUND - 1.0 && after + 150.0 <= open.width() - AROUND + 1.0,
                "{x}"
            );
        }
    }

    #[test]
    fn a_wide_bar_moves_in_from_the_edge_but_not_from_another_screen() {
        let screen = Some(vec2(1280.0, 800.0));
        let (rect, _) = window_place(pos2(1200.0, 736.0), 500.0, false, screen);
        assert!(rect.right() - AROUND <= 1272.0);
        let (rect, middle) = window_place(pos2(1900.0, 736.0), 500.0, false, screen);
        assert_eq!(rect.left() + middle, 1900.0);
    }
}
