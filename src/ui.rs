//! Hed's look: colours, icons and controls. Everything lays itself out in the reading
//! direction of the interface language.

use egui::{
    Align, Color32, CornerRadius, CursorIcon, FontId, Frame, Id, Layout, Margin, Painter, Pos2,
    Rect, Response, Role, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, Vec2, WidgetInfo, pos2,
    vec2,
};

pub use crate::fonts::{Weight, font, mono};
use crate::{bidi, lang::rtl};

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

pub const BG: Color32 = rgb(0x0D1312);
pub const PANEL: Color32 = rgb(0x131B19);
pub const RAISED: Color32 = rgb(0x1B2624);
pub const CHIP: Color32 = rgb(0x212C2A);
pub const LINE: Color32 = rgb(0x283533);
pub const EDGE: Color32 = rgb(0x33423F);
pub const FIELD: Color32 = rgb(0x41524F);
pub const OUTLINE: Color32 = rgb(0x536662);
pub const TEXT: Color32 = rgb(0xEBF2F1);
pub const BODY: Color32 = rgb(0xD7E1DF);
pub const SOFT: Color32 = rgb(0xBFCCCA);
pub const MUTED: Color32 = rgb(0x9AAAA7);
pub const GRIP: Color32 = rgb(0x849692);
/// Me, and anything that stays on this computer.
pub const ACCENT: Color32 = rgb(0x2FE3A5);
/// The other side, and anything that goes out.
pub const OTHER: Color32 = rgb(0xA98BFF);
/// Something went wrong or needs attention.
pub const WARN: Color32 = rgb(0xFFC94D);
pub const RED: Color32 = rgb(0xFF5F6B);
/// Selected text.
const SELECTION: Color32 = rgb(0x246851);
const WARN_BG: Color32 = rgb(0x292512);
const WARN_TEXT: Color32 = rgb(0xFFE7A6);

pub fn install(ctx: &egui::Context) {
    crate::fonts::install(ctx);
    ctx.set_theme(egui::Theme::Dark);
    ctx.global_style_mut(|style| {
        style.spacing.item_spacing = vec2(8.0, 8.0);
        style.spacing.scroll = egui::style::ScrollStyle::thin();
        style
            .text_styles
            .insert(egui::TextStyle::Body, font(16.0, Weight::Regular));
        style
            .text_styles
            .insert(egui::TextStyle::Button, font(15.0, Weight::Medium));
        style
            .text_styles
            .insert(egui::TextStyle::Small, font(14.0, Weight::Regular));
        style
            .text_styles
            .insert(egui::TextStyle::Monospace, mono(14.0));
        let v = &mut style.visuals;
        v.override_text_color = Some(TEXT);
        v.weak_text_color = Some(MUTED);
        v.panel_fill = BG;
        v.window_fill = PANEL;
        v.window_stroke = Stroke::new(1.0, EDGE);
        v.window_corner_radius = CornerRadius::same(12);
        v.menu_corner_radius = CornerRadius::same(12);
        v.extreme_bg_color = PANEL;
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
        v.selection.bg_fill = SELECTION;
        v.selection.stroke = Stroke::new(1.0, TEXT);
        v.text_cursor.stroke = Stroke::new(2.0, ACCENT);
    });
}

// ---------- layout ----------

/// Side by side in reading order, centred on one line.
pub fn reading() -> Layout {
    if rtl() {
        Layout::right_to_left(Align::Center)
    } else {
        Layout::left_to_right(Align::Center)
    }
}

/// The far end first: what comes last in the reading order.
pub fn reading_end() -> Layout {
    if rtl() {
        Layout::left_to_right(Align::Center)
    } else {
        Layout::right_to_left(Align::Center)
    }
}

/// Below each other, starting at the reading side.
pub fn stacked() -> Layout {
    Layout::top_down(if rtl() { Align::RIGHT } else { Align::LEFT })
}

pub fn row<R>(ui: &mut Ui, height: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let size = vec2(ui.available_width(), height);
    ui.allocate_ui_with_layout(size, reading(), add).inner
}

/// A row that continues below when it's full.
pub fn wrapped<R>(ui: &mut Ui, height: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let size = vec2(ui.available_width(), height);
    ui.allocate_ui_with_layout(size, reading().with_main_wrap(true), add)
        .inner
}

/// Cells of equal width, as many beside each other as fit at `min` wide.
pub fn grid(ui: &mut Ui, min: f32, gap: f32, count: usize, mut cell: impl FnMut(&mut Ui, usize)) {
    let full = ui.available_width();
    let columns = (((full + gap) / (min + gap)).floor() as usize).clamp(1, count.max(1));
    let width = (full - gap * (columns - 1) as f32) / columns as f32;
    for start in (0..count).step_by(columns) {
        let area = Rect::from_min_size(ui.cursor().left_top(), vec2(full, 0.0));
        let mut height: f32 = 0.0;
        for i in start..(start + columns).min(count) {
            let offset = (i - start) as f32 * (width + gap);
            let x = if rtl() {
                area.right() - offset - width
            } else {
                area.left() + offset
            };
            let rect = Rect::from_min_size(pos2(x, area.top()), vec2(width, f32::INFINITY));
            let builder = UiBuilder::new()
                .id_salt(("cell", i))
                .max_rect(rect)
                .layout(stacked());
            let mut child = ui.new_child(builder);
            cell(&mut child, i);
            height = height.max(child.min_rect().height());
        }
        ui.allocate_space(vec2(full, height));
        if start + columns < count {
            ui.add_space(gap - ui.spacing().item_spacing.y);
        }
    }
}

pub fn card<R>(
    ui: &mut Ui,
    fill: Color32,
    radius: u8,
    margin: Margin,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    Frame::new()
        .fill(fill)
        .corner_radius(radius)
        .inner_margin(margin)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.with_layout(stacked(), add).inner
        })
        .inner
}

// ---------- text ----------

/// One line of interface text.
pub fn text(ui: &mut Ui, text: &str, font: FontId, color: Color32) -> Response {
    line(ui, text, font, color, Some(rtl()))
}

fn line(ui: &mut Ui, text: &str, font: FontId, color: Color32, dir: Option<bool>) -> Response {
    let galley = bidi::line(ui.ctx(), text, font, color, dir);
    let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, true, text));
    ui.painter().galley(rect.min, galley, color);
    response
}

/// Wrapped interface text.
pub fn para(ui: &mut Ui, text: &str, size: f32, color: Color32) {
    bidi::paragraph(ui, text, font(size, Weight::Regular), color, rtl());
}

pub fn para_with(ui: &mut Ui, text: &str, font: FontId, color: Color32) {
    bidi::paragraph(ui, text, font, color, rtl());
}

/// The title of a section.
pub fn heading(ui: &mut Ui, text: &str) {
    self::text(ui, text, font(22.0, Weight::Semi), TEXT);
}

/// Small explanation under something.
pub fn help(ui: &mut Ui, text: &str) {
    para(ui, text, 14.0, MUTED);
}

/// A name or path, on one line, cut when it doesn't fit.
pub fn name(ui: &mut Ui, text: &str, font: FontId, color: Color32) -> Response {
    let shown = bidi::fit(ui.ctx(), text, &font, ui.available_width());
    line(ui, &shown, font, color, None)
}

pub fn warning(ui: &mut Ui, text: &str) {
    card(ui, WARN_BG, 12, Margin::symmetric(18, 14), |ui| {
        para(ui, text, 16.0, WARN_TEXT)
    });
}

pub fn tip(response: Response, text: &str) -> Response {
    response.on_hover_ui(|ui| {
        self::text(ui, text, font(14.0, Weight::Regular), TEXT);
    })
}

// ---------- icons ----------

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    /// Record.
    Dot,
    Stop,
    Mic,
    Notes,
    Check,
    Sliders,
    Down,
    Folder,
}

/// Draws an icon in `color`.
pub fn icon(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let scale = rect.width() / 24.0;
    let at = |x: f32, y: f32| rect.min + vec2(x, y) * scale;
    let stroke = Stroke::new(1.9 * scale, color);
    let path = |points: &[(f32, f32)], closed: bool| {
        let points: Vec<Pos2> = points.iter().map(|&(x, y)| at(x, y)).collect();
        painter.add(if closed {
            Shape::closed_line(points, stroke)
        } else {
            Shape::line(points, stroke)
        });
    };
    match icon {
        Icon::Dot => {
            painter.circle_filled(rect.center(), 5.0, color);
        }
        Icon::Stop => {
            painter.rect_filled(
                Rect::from_center_size(rect.center(), Vec2::splat(13.0)),
                2.5,
                color,
            );
        }
        Icon::Mic => {
            let body = Rect::from_min_max(at(9.0, 3.0), at(15.0, 14.0));
            painter.rect_stroke(body, 3.0 * scale, stroke, StrokeKind::Middle);
            arc(
                painter,
                at(12.0, 11.5),
                6.5 * scale,
                0.0,
                std::f32::consts::PI,
                stroke,
            );
            path(&[(12.0, 18.0), (12.0, 21.0)], false);
        }
        Icon::Notes => {
            path(
                &[
                    (20.0, 12.5),
                    (20.0, 19.0),
                    (19.5, 20.1),
                    (18.5, 20.5),
                    (5.5, 20.5),
                    (4.4, 20.1),
                    (4.0, 19.0),
                    (4.0, 6.0),
                    (4.4, 4.9),
                    (5.5, 4.5),
                    (12.0, 4.5),
                ],
                false,
            );
            path(
                &[
                    (9.0, 15.5),
                    (9.7, 12.3),
                    (18.0, 4.0),
                    (20.5, 6.5),
                    (12.2, 14.8),
                ],
                true,
            );
        }
        Icon::Check => path(&[(5.0, 12.5), (9.5, 17.0), (19.0, 7.5)], false),
        Icon::Sliders => {
            for (from, to, y) in [
                (4.0, 13.0, 7.0),
                (19.0, 20.0, 7.0),
                (4.0, 5.0, 17.0),
                (11.0, 20.0, 17.0),
            ] {
                path(&[(from, y), (to, y)], false);
            }
            painter.circle_stroke(at(16.0, 7.0), 2.6 * scale, stroke);
            painter.circle_stroke(at(8.0, 17.0), 2.6 * scale, stroke);
        }
        Icon::Down => path(&[(6.0, 9.5), (12.0, 15.5), (18.0, 9.5)], false),
        Icon::Folder => path(
            &[
                (3.0, 6.5),
                (3.4, 5.4),
                (4.5, 5.0),
                (9.0, 5.0),
                (11.2, 7.5),
                (19.5, 7.5),
                (20.6, 7.9),
                (21.0, 9.0),
                (21.0, 18.0),
                (20.6, 19.1),
                (19.5, 19.5),
                (4.5, 19.5),
                (3.4, 19.1),
                (3.0, 18.0),
            ],
            true,
        ),
    }
}

/// An arc from `from` to `to`, in radians clockwise from the right.
fn arc(painter: &Painter, center: Pos2, radius: f32, from: f32, to: f32, stroke: Stroke) {
    let points = (0..=20)
        .map(|i| center + radius * Vec2::angled(from + (to - from) * i as f32 / 20.0))
        .collect();
    painter.add(Shape::line(points, stroke));
}

/// Sound waves reaching a listener: mine near, theirs far.
pub fn logo(painter: &Painter, rect: Rect) {
    let scale = rect.width() / 36.0;
    let at = |x: f32, y: f32| rect.min + vec2(x, y) * scale;
    painter.circle_filled(at(28.0, 18.0), 3.4 * scale, TEXT);
    for (x, radius, half, color) in [
        (28.55, 11.0, 7.5f32, ACCENT),
        (27.35, 18.0, 11.5, ACCENT.gamma_multiply(0.65)),
        (26.5, 25.0, 15.0, OTHER.gamma_multiply(0.8)),
    ] {
        let reach = (half / radius).asin();
        let left = std::f32::consts::PI;
        arc(
            painter,
            at(x, 18.0),
            radius * scale,
            left - reach,
            left + reach,
            Stroke::new(2.7 * scale, color),
        );
    }
}

/// Bars for how loud each side is: me above the line, them below. Values are 0 to 1.
pub fn wave(painter: &Painter, rect: Rect, bars: &[(f32, Option<f32>)], reach: f32) {
    let middle = rect.center().y;
    for (i, (me, them)) in bars.iter().enumerate() {
        let x = rect.left() + i as f32 * 6.0;
        let bar = |from: f32, to: f32, color| {
            painter.rect_filled(
                Rect::from_min_max(pos2(x, from), pos2(x + 3.0, to)),
                1.5,
                color,
            );
        };
        let lift = if them.is_some() { 1.0 } else { -reach / 2.0 };
        let top = 3.0 + me.clamp(0.0, 1.0) * (reach - 3.0);
        bar(middle - lift - top, middle - lift, ACCENT);
        if let Some(them) = them {
            let low = 3.0 + them.clamp(0.0, 1.0) * (reach - 3.0);
            bar(middle + 1.0, middle + 1.0 + low, OTHER);
        }
    }
}

/// The still picture of a conversation in the settings card.
pub fn conversation(ui: &mut Ui) {
    const ME: [u8; 44] = [
        4, 7, 5, 5, 10, 11, 10, 14, 6, 7, 22, 8, 21, 10, 9, 20, 25, 13, 22, 8, 6, 31, 15, 23, 12,
        11, 19, 28, 8, 19, 7, 4, 23, 15, 14, 9, 8, 10, 15, 4, 8, 5, 4, 5,
    ];
    const THEM: [u8; 44] = [
        3, 3, 4, 7, 3, 10, 5, 5, 11, 12, 10, 13, 5, 6, 19, 7, 18, 8, 7, 16, 20, 10, 17, 6, 5, 22,
        10, 16, 8, 7, 12, 18, 5, 12, 5, 3, 13, 8, 7, 5, 4, 5, 5, 3,
    ];
    let (rect, _) = ui.allocate_exact_size(vec2(261.0, 68.0), Sense::hover());
    let scale = |v: u8| (v as f32 - 3.0) / 29.0;
    let bars: Vec<_> = ME
        .iter()
        .zip(THEM)
        .map(|(&a, b)| (scale(a), Some(scale(b))))
        .collect();
    wave(ui.painter(), rect, &bars, 32.0);
}

/// The mark next to a speaker's name: round for me, square for them.
pub fn speaker_mark(ui: &mut Ui, me: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
    if me {
        ui.painter().circle_filled(rect.center(), 5.0, ACCENT);
    } else {
        ui.painter().rect_filled(rect, 3.0, OTHER);
    }
}

// ---------- controls ----------

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// The one thing to do here.
    Primary,
    Outline,
    Chip,
    Ghost,
    /// Red text, for what can't be taken back.
    Danger,
}

pub fn button(ui: &mut Ui, label: &str, kind: Kind) -> Response {
    button_with(ui, None, label, kind, true, 44.0)
}

pub fn button_with(
    ui: &mut Ui,
    mark: Option<Icon>,
    label: &str,
    kind: Kind,
    enabled: bool,
    height: f32,
) -> Response {
    let size = vec2(button_width(ui.ctx(), mark, label, kind), height);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let id = ui.next_auto_id().with(label);
    button_at(ui, rect, id, mark, label, kind, enabled)
}

fn button_font(kind: Kind) -> FontId {
    match kind {
        Kind::Primary => font(16.0, Weight::Semi),
        Kind::Chip | Kind::Ghost => font(15.0, Weight::Semi),
        Kind::Outline | Kind::Danger => font(15.0, Weight::Medium),
    }
}

fn mark_width(mark: Option<Icon>) -> f32 {
    match mark {
        None => 0.0,
        Some(Icon::Dot) => 18.0,
        Some(_) => 28.0,
    }
}

pub fn button_width(ctx: &egui::Context, mark: Option<Icon>, label: &str, kind: Kind) -> f32 {
    let padding = if matches!(kind, Kind::Primary | Kind::Outline | Kind::Danger) {
        40.0
    } else {
        32.0
    };
    bidi::measure(ctx, label, &button_font(kind)) + mark_width(mark) + padding
}

/// A button in a place chosen by the caller.
pub fn button_at(
    ui: &Ui,
    rect: Rect,
    id: Id,
    mark: Option<Icon>,
    label: &str,
    kind: Kind,
    enabled: bool,
) -> Response {
    let response = ui.interact(
        rect,
        id,
        if enabled {
            Sense::click()
        } else {
            Sense::hover()
        },
    );
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
    let (fill, stroke, color) = match kind {
        Kind::Primary => (ACCENT, Color32::TRANSPARENT, BG),
        Kind::Outline => (Color32::TRANSPARENT, OUTLINE, TEXT),
        Kind::Chip => (CHIP, Color32::TRANSPARENT, TEXT),
        Kind::Ghost => (Color32::TRANSPARENT, Color32::TRANSPARENT, SOFT),
        Kind::Danger => (Color32::TRANSPARENT, RED, RED),
    };
    let dim = |c: Color32| if enabled { c } else { c.gamma_multiply(0.45) };
    let radius = if matches!(kind, Kind::Chip | Kind::Ghost) {
        rect.height() / 2.0
    } else {
        10.0
    };
    let painter = ui.painter();
    painter.rect(
        rect,
        radius,
        dim(fill),
        Stroke::new(1.0, dim(stroke)),
        StrokeKind::Inside,
    );
    hover(ui, &response, rect, radius);
    let galley = bidi::line(ui.ctx(), label, button_font(kind), dim(color), Some(rtl()));
    let width = galley.size().x + mark_width(mark);
    let left = rect.center().x - width / 2.0;
    let text_x = if rtl() { left } else { left + mark_width(mark) };
    if let Some(mark) = mark {
        let side = if mark == Icon::Dot { 10.0 } else { 20.0 };
        let x = if rtl() { left + width - side } else { left };
        let place = Rect::from_min_size(pos2(x, rect.center().y - side / 2.0), Vec2::splat(side));
        // The record dot is red, except on the accent colour, where red is hard to see.
        let red = mark == Icon::Dot && !matches!(kind, Kind::Primary);
        icon(painter, place, mark, dim(if red { RED } else { color }));
    }
    painter.galley(
        pos2(text_x, rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
    pointer(response)
}

/// A round button with only an icon; `label` is for the tooltip and screen readers.
pub fn icon_button(ui: &mut Ui, mark: Icon, label: &str) -> Response {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
    let id = ui.next_auto_id().with(label);
    icon_button_at(ui, rect, id, mark, label, Color32::TRANSPARENT, SOFT)
}

pub fn icon_button_at(
    ui: &Ui,
    rect: Rect,
    id: Id,
    mark: Icon,
    label: &str,
    fill: Color32,
    color: Color32,
) -> Response {
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    ui.painter().rect_filled(rect, rect.height() / 2.0, fill);
    hover(ui, &response, rect, rect.height() / 2.0);
    icon(
        ui.painter(),
        Rect::from_center_size(rect.center(), Vec2::splat(20.0)),
        mark,
        color,
    );
    tip(pointer(response), label)
}

fn pointer(response: Response) -> Response {
    if response.sense.senses_click() {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Lightens what the pointer is on, and rings what the keyboard is on.
fn hover(ui: &Ui, response: &Response, rect: Rect, radius: f32) {
    if response.hovered() && response.sense.senses_click() {
        ui.painter().rect_filled(
            rect,
            radius,
            Color32::from_white_alpha(if response.is_pointer_button_down_on() {
                6
            } else {
                14
            }),
        );
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(3.0),
            radius + 3.0,
            Stroke::new(2.0, ACCENT),
            StrokeKind::Middle,
        );
    }
}

/// A line in the side list. Full width.
pub fn nav_item(
    ui: &mut Ui,
    label: &str,
    selected: bool,
    mark: Option<Icon>,
    height: f32,
) -> Response {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::ListItem, true, selected, label));
    if selected {
        ui.painter().rect_filled(rect, 8.0, RAISED);
    }
    hover(ui, &response, rect, 8.0);
    let inner = rect.shrink2(vec2(12.0, 0.0));
    let used = mark_width(mark);
    if let Some(mark) = mark {
        let side = if mark == Icon::Dot { 10.0 } else { 20.0 };
        let x = if rtl() {
            inner.right() - side
        } else {
            inner.left()
        };
        icon(
            ui.painter(),
            Rect::from_min_size(pos2(x, rect.center().y - side / 2.0), Vec2::splat(side)),
            mark,
            if mark == Icon::Dot { RED } else { SOFT },
        );
    }
    let color = if selected { TEXT } else { SOFT };
    let face = font(15.0, Weight::Medium);
    let shown = bidi::fit(ui.ctx(), label, &face, inner.width() - used);
    let galley = bidi::line(ui.ctx(), &shown, face, color, None);
    let x = if rtl() {
        inner.right() - used - galley.size().x
    } else {
        inner.left() + used
    };
    ui.painter().galley(
        pos2(x, rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
    pointer(response)
}

/// Tabs with a line under the open one. Returns the one clicked.
pub fn tabs<T: Copy + PartialEq>(ui: &mut Ui, current: T, tabs: &[(T, String)]) -> Option<T> {
    let mut picked = None;
    let area = row(ui, 44.0, |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (tab, label) in tabs {
            let on = *tab == current;
            let color = if on { TEXT } else { MUTED };
            let galley = bidi::line(
                ui.ctx(),
                label,
                font(15.0, Weight::Semi),
                color,
                Some(rtl()),
            );
            let (rect, response) =
                ui.allocate_exact_size(vec2(galley.size().x + 24.0, 44.0), Sense::click());
            response.widget_info(|| WidgetInfo::selected(Role::Tab, true, on, label));
            hover(ui, &response, rect, 6.0);
            ui.painter()
                .galley(rect.center() - galley.size() / 2.0, galley, color);
            if on {
                let line = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 2.5), rect.max);
                ui.painter().rect_filled(line, 0.0, ACCENT);
            }
            if pointer(response).clicked() {
                picked = Some(*tab);
            }
        }
        ui.max_rect()
    });
    ui.painter()
        .hline(area.x_range(), area.bottom(), Stroke::new(1.0, LINE));
    picked
}

fn switch(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(vec2(52.0, 44.0), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, *on, label));
    let track = Rect::from_center_size(rect.center(), vec2(52.0, 30.0));
    ui.painter()
        .rect_filled(track, 15.0, if *on { ACCENT } else { FIELD });
    hover(ui, &response, track, 15.0);
    let how = ui.ctx().animate_bool(response.id, *on);
    let how = if rtl() { 1.0 - how } else { how };
    let x = egui::lerp(track.left() + 15.0..=track.right() - 15.0, how);
    ui.painter()
        .circle_filled(pos2(x, track.center().y), 11.0, if *on { BG } else { TEXT });
    pointer(response)
}

/// A switch with what it does next to it; `end` draws at the far side. True when changed.
pub fn switch_row(
    ui: &mut Ui,
    on: &mut bool,
    title: &str,
    about: &str,
    end: impl FnOnce(&mut Ui),
) -> bool {
    row(ui, 56.0, |ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        let changed = switch(ui, on, title).changed();
        let rest = vec2(ui.available_width(), 56.0);
        ui.allocate_ui_with_layout(rest, reading_end(), |ui| {
            end(ui);
            let size = vec2(ui.available_width(), 46.0);
            ui.allocate_ui_with_layout(size, stacked(), |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                text(ui, title, font(16.0, Weight::Medium), TEXT);
                help(ui, about);
            });
        });
        changed
    })
}

fn radio(painter: &Painter, center: Pos2, on: bool) {
    painter.circle_stroke(center, 8.5, Stroke::new(1.5, if on { ACCENT } else { GRIP }));
    if on {
        painter.circle_filled(center, 5.0, ACCENT);
    }
}

/// One row of a list to pick from. `rest` draws what follows the circle. True when clicked.
pub fn radio_row(
    ui: &mut Ui,
    on: bool,
    last: bool,
    label: &str,
    rest: impl FnOnce(&mut Ui),
) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, label));
    if on {
        ui.painter().rect_filled(rect, 0.0, RAISED);
    }
    hover(ui, &response, rect, 0.0);
    if !last {
        ui.painter()
            .hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, LINE));
    }
    let inner = rect.shrink2(vec2(18.0, 0.0));
    let mut child = ui.new_child(UiBuilder::new().max_rect(inner).layout(reading()));
    child.spacing_mut().item_spacing.x = 14.0;
    let (circle, _) = child.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
    radio(child.painter(), circle.center(), on);
    rest(&mut child);
    pointer(response).clicked()
}

fn edge(focused: bool) -> Stroke {
    if focused {
        Stroke::new(2.0, ACCENT)
    } else {
        Stroke::new(1.0, FIELD)
    }
}

/// A one-line text field. `hint` shows while it's empty.
pub fn field(
    ui: &mut Ui,
    value: &mut String,
    hint: &str,
    width: f32,
    technical: bool,
    secret: bool,
) -> Response {
    let (rect, around) = ui.allocate_exact_size(vec2(width, 48.0), Sense::click());
    let face = if technical {
        mono(14.0)
    } else {
        font(16.0, Weight::Regular)
    };
    let align = if technical {
        egui::Align2::LEFT_CENTER
    } else {
        egui::Align2([bidi::field_align(value).x(), Align::Center])
    };
    let before = ui.painter().add(Shape::Noop);
    if value.is_empty() && !hint.is_empty() {
        let inner = rect.shrink2(vec2(14.0, 0.0));
        let hint = bidi::line(ui.ctx(), hint, face.clone(), MUTED, Some(rtl()));
        let x = if rtl() {
            inner.right() - hint.size().x
        } else {
            inner.left()
        };
        ui.painter()
            .galley(pos2(x, inner.center().y - hint.size().y / 2.0), hint, MUTED);
    }
    let mut lay = bidi::layouter(face.clone(), None);
    let mut edit = egui::TextEdit::singleline(value)
        .font(face)
        .frame(Frame::NONE)
        .margin(Margin::ZERO)
        .align(align)
        .password(secret);
    if !secret {
        edit = edit.layouter(&mut lay);
    }
    let response = ui.put(rect.shrink2(vec2(14.0, 0.0)), edit);
    if around.clicked() {
        response.request_focus();
    }
    ui.painter().set(
        before,
        egui::epaint::RectShape::new(
            rect,
            10.0,
            PANEL,
            edge(response.has_focus()),
            StrokeKind::Inside,
        ),
    );
    response
}

/// A labelled text field over the full width.
pub fn labelled(ui: &mut Ui, label: &str, value: &mut String, secret: bool) -> bool {
    text(ui, label, font(16.0, Weight::Medium), TEXT);
    let width = ui.available_width();
    field(ui, value, "", width, true, secret).changed()
}

/// A drop-down list. `add` draws the options, with `option`.
pub fn select(
    ui: &mut Ui,
    label: &str,
    current: &str,
    width: f32,
    height: f32,
    add: impl FnOnce(&mut Ui),
) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    response
        .widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, format!("{label}: {current}")));
    ui.painter().rect(
        rect,
        10.0,
        PANEL,
        edge(response.has_focus()),
        StrokeKind::Inside,
    );
    hover(ui, &response, rect, 10.0);
    let inner = rect.shrink2(vec2(14.0, 0.0));
    let face = font(if height < 44.0 { 15.0 } else { 16.0 }, Weight::Regular);
    let shown = bidi::fit(ui.ctx(), current, &face, inner.width() - 24.0);
    let galley = bidi::line(ui.ctx(), &shown, face, TEXT, None);
    let (text_x, icon_x) = if rtl() {
        (inner.right() - galley.size().x, inner.left() + 8.0)
    } else {
        (inner.left(), inner.right() - 8.0)
    };
    ui.painter().galley(
        pos2(text_x, rect.center().y - galley.size().y / 2.0),
        galley,
        TEXT,
    );
    icon(
        ui.painter(),
        Rect::from_center_size(pos2(icon_x, rect.center().y), Vec2::splat(16.0)),
        Icon::Down,
        SOFT,
    );
    let response = pointer(response);
    egui::Popup::menu(&response)
        .width(width.max(180.0))
        .show(|ui| {
            egui::ScrollArea::vertical()
                .max_height(360.0)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.with_layout(stacked(), add);
                });
        });
    response
}

pub fn option(ui: &mut Ui, label: &str, selected: bool) -> bool {
    nav_item(ui, label, selected, None, 36.0).clicked()
}

/// Sets `value` to `option` when its line is picked. True when that changed it.
pub fn pick<T: PartialEq>(ui: &mut Ui, value: &mut T, option: T, label: &str) -> bool {
    let on = *value == option;
    let clicked = self::option(ui, label, on);
    if clicked && !on {
        *value = option;
        return true;
    }
    false
}

/// A box to tick, 20 pixels big.
pub fn checkbox(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(vec2(20.0, 32.0), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, *on, label));
    let square = Rect::from_center_size(rect.center(), Vec2::splat(20.0));
    let (fill, line) = if *on { (ACCENT, ACCENT) } else { (PANEL, GRIP) };
    ui.painter().rect(
        square,
        5.0,
        fill,
        Stroke::new(1.5, line),
        StrokeKind::Inside,
    );
    if *on {
        icon(ui.painter(), square.shrink(2.0), Icon::Check, BG);
    }
    hover(ui, &response, square, 5.0);
    pointer(response)
}

pub fn progress(ui: &mut Ui, share: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
    ui.painter().rect_filled(rect, 3.0, RAISED);
    let mut done = rect;
    done.set_width(rect.width() * share.clamp(0.0, 1.0));
    if rtl() {
        done = done.translate(vec2(rect.width() - done.width(), 0.0));
    }
    ui.painter().rect_filled(done, 3.0, ACCENT);
}
