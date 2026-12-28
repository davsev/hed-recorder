//! Right-to-left text (Hebrew, Arabic) for egui, which lays text out left to right only.
//!
//! The text is put in visual order with the Unicode bidi algorithm. egui's shaper would
//! reverse each right-to-left run a second time, so every right-to-left character is laid
//! out as a section of its own, where reversing changes nothing.

use std::sync::Arc;

use egui::text::{LayoutJob, TextFormat};
use egui::{Align, Color32, Context, FontId, Galley, Ui};
use unicode_bidi::BidiInfo;

fn is_rtl_char(c: char) -> bool {
    matches!(c as u32, 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF)
}

pub fn has_rtl(text: &str) -> bool {
    text.chars().any(is_rtl_char)
}

/// Whether a paragraph reads right to left (its first strong letter is RTL).
pub fn is_rtl(text: &str) -> bool {
    // A to-do box ("- [x] ") says nothing about the direction.
    let t = text.trim_start();
    let t = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")).unwrap_or(t);
    let t = ["[ ]", "[x]", "[X]"].iter().find_map(|b| t.strip_prefix(b)).unwrap_or(t);
    t.chars().find(|c| c.is_alphabetic()).is_some_and(is_rtl_char)
}

/// One line (no newline) in left-to-right display order. Keeps the same characters,
/// except that brackets inside right-to-left text are mirrored, so text field cursors
/// still line up.
pub fn visual(line: &str) -> String {
    visual_in(line, is_rtl(line))
}

/// Like `visual`, in a paragraph that reads right to left or not whatever its first letter is.
fn visual_in(line: &str, rtl: bool) -> String {
    if !rtl && !has_rtl(line) {
        return line.to_string();
    }
    let base = if rtl { unicode_bidi::Level::rtl() } else { unicode_bidi::Level::ltr() };
    let info = BidiInfo::new(line, Some(base));
    let Some(para) = info.paragraphs.first() else {
        return line.to_string();
    };
    let levels = info.reordered_levels_per_char(para, 0..line.len());
    let chars: Vec<char> = line.chars().collect();
    if levels.len() != chars.len() {
        return line.to_string();
    }
    BidiInfo::reorder_visual(&levels)
        .into_iter()
        .map(|i| if levels[i].is_rtl() { mirror(chars[i]) } else { chars[i] })
        .collect()
}

/// Isolates keep something like "1.6 GB" in one piece inside Hebrew. They have done their
/// work once the line is in visual order.
fn is_isolate(c: char) -> bool {
    matches!(c, '\u{2066}'..='\u{2069}')
}

fn mirror(c: char) -> char {
    match c {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '{' => '}',
        '}' => '{',
        '<' => '>',
        '>' => '<',
        '«' => '»',
        '»' => '«',
        other => other,
    }
}

/// A layout job for text already in visual order.
fn job(visual_text: &str, format: &TextFormat, wrap: f32, halign: Align) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap;
    job.halign = halign;
    job.text = visual_text.to_string();
    // `LayoutJob::append` would merge these, so sections are pushed by hand.
    let mut push = |range: std::ops::Range<usize>| {
        if !range.is_empty() {
            let bytes = egui::text::ByteIndex(range.start)..egui::text::ByteIndex(range.end);
            job.sections.push(egui::text::LayoutSection::new(bytes, format.clone()));
        }
    };
    let mut plain_from = 0;
    for (i, c) in visual_text.char_indices() {
        if is_rtl_char(c) {
            push(plain_from..i);
            push(i..i + c.len_utf8());
            plain_from = i + c.len_utf8();
        }
    }
    push(plain_from..visual_text.len());
    job
}

fn format(font: FontId, color: Color32, line_height: Option<f32>) -> TextFormat {
    TextFormat { line_height, ..TextFormat::simple(font, color) }
}

/// Splits a paragraph into lines that fit `width`, in logical order.
fn wrap_lines(ctx: &Context, text: &str, font: &FontId, width: f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split(' ') {
        let candidate = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
        if !line.is_empty() && measure(ctx, &candidate, font) > width {
            lines.push(std::mem::take(&mut line));
            line = word.to_string();
        } else {
            line = candidate;
        }
    }
    lines.push(line);
    lines
}

/// How wide one line is.
pub fn measure(ctx: &Context, text: &str, font: &FontId) -> f32 {
    line(ctx, text, font.clone(), Color32::WHITE, None).size().x
}

/// One unwrapped line. `rtl` is the direction it reads in; `None` goes by its first letter.
pub fn line(ctx: &Context, text: &str, font: FontId, color: Color32, rtl: Option<bool>) -> Arc<Galley> {
    let mut shown = visual_in(text, rtl.unwrap_or_else(|| is_rtl(text)));
    shown.retain(|c| !is_isolate(c));
    ctx.fonts_mut(|f| f.layout_job(job(&shown, &format(font, color, None), f32::INFINITY, Align::LEFT)))
}

/// `text`, cut with "…" at its end (the left end in Hebrew) when it's wider than `width`.
pub fn fit(ctx: &Context, text: &str, font: &FontId, width: f32) -> String {
    let text = text.lines().next().unwrap_or("");
    if measure(ctx, text, font) <= width {
        return text.to_string();
    }
    let ends: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    let fits = ends.partition_point(|&i| measure(ctx, &format!("{}…", &text[..i]), font) <= width);
    format!("{}…", text[..ends[fits.saturating_sub(1)]].trim_end())
}

/// Wrapped text in the interface's own direction.
pub fn paragraph(ui: &mut Ui, text: &str, font: FontId, color: Color32, rtl: bool) {
    let height = (font.size * 1.5).round();
    let width = ui.available_width().max(50.0);
    let lines: Vec<String> =
        text.split('\n').flat_map(|p| wrap_lines(ui.ctx(), p, &font, width)).collect();
    let size = egui::vec2(width, height * lines.len() as f32);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
    for (i, l) in lines.iter().enumerate() {
        let galley = line(ui.ctx(), l, font.clone(), color, Some(rtl));
        let x = if rtl { rect.right() - galley.size().x } else { rect.left() };
        let y = rect.top() + height * i as f32 + (height - galley.size().y) / 2.0;
        ui.painter().galley(egui::pos2(x, y), galley, color);
    }
}

/// Shows text a person wrote or said: selectable, wrapped, in the right order, and
/// right-aligned when the paragraph is right to left.
pub fn label(ui: &mut Ui, text: &str, font: FontId, color: Color32) {
    let height = Some((font.size * 1.5).round());
    let format = format(font.clone(), color, height);
    if !has_rtl(text) {
        let mut job = LayoutJob::single_section(text.to_string(), format);
        job.wrap.max_width = ui.available_width();
        ui.with_layout(egui::Layout::top_down(Align::LEFT), |ui| ui.label(job));
        return;
    }
    let width = ui.available_width().max(50.0);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for paragraph in text.split('\n') {
            let rtl = is_rtl(paragraph);
            let align = if rtl { Align::RIGHT } else { Align::LEFT };
            for line in wrap_lines(ui.ctx(), paragraph, &font, width) {
                let shown = visual_in(&line, rtl);
                let galley = ui.fonts_mut(|f| f.layout_job(job(&shown, &format, f32::INFINITY, Align::LEFT)));
                ui.with_layout(egui::Layout::top_down(align), |ui| {
                    ui.add(egui::Label::new(galley).extend());
                });
            }
        }
    });
}

/// Where a text field should put its text: on the right when it reads right to left. An
/// empty field follows the interface.
pub fn field_align(text: &str) -> egui::Align2 {
    let rtl = if text.trim().is_empty() { crate::lang::rtl() } else { is_rtl(text) };
    if rtl { egui::Align2::RIGHT_TOP } else { egui::Align2::LEFT_TOP }
}

/// A layouter for text fields: shows each line in visual order, right-aligned when the
/// field's text reads right to left. The cursor follows logical order.
pub fn layouter(font: FontId, line_height: Option<f32>) -> impl FnMut(&Ui, &dyn egui::TextBuffer, f32) -> Arc<Galley> {
    move |ui, buf, wrap| {
        let text = buf.as_str();
        let color = ui.visuals().text_color();
        let shown: String = if has_rtl(text) {
            text.split('\n').map(visual).collect::<Vec<_>>().join("\n")
        } else {
            text.to_string()
        };
        // Right-aligning needs a finite width; single-line fields use `TextEdit::horizontal_align`.
        let align = if is_rtl(text) && wrap.is_finite() { Align::RIGHT } else { Align::LEFT };
        let format = format(font.clone(), color, line_height);
        ui.fonts_mut(|f| f.layout_job(job(&shown, &format, wrap, align)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hebrew_words_come_out_right_to_left() {
        // "שלום עולם" is shown with עולם on the left.
        assert_eq!(visual("שלום עולם"), "םלוע םולש");
    }

    #[test]
    fn english_inside_hebrew_keeps_its_order() {
        let v = visual("באג ב-Safari");
        assert!(v.contains("Safari"), "{v}");
        assert!(v.starts_with("Safari"), "{v}");
    }

    #[test]
    fn brackets_are_mirrored_in_hebrew() {
        // Read right to left, "(כן)" must still open with "(".
        assert_eq!(visual("(כן)"), "(ןכ)");
    }

    #[test]
    fn todo_box_does_not_flip_a_hebrew_line() {
        assert!(is_rtl("- [x] ליאו: לבדוק"));
        assert!(visual("- [x] ליאו").ends_with("[x] -"), "{}", visual("- [x] ליאו"));
    }

    #[test]
    fn plain_english_is_untouched() {
        assert_eq!(visual("Hello, world."), "Hello, world.");
        assert!(!is_rtl("Hello שלום") && is_rtl("שלום Hello"));
    }

    #[test]
    fn interface_text_keeps_its_direction_whatever_it_starts_with() {
        assert!(visual_in("Hed ישאל", true).ends_with("Hed"));
        // Without the isolate this would read "GB 1.6".
        let v = visual_in("הורדה של \u{2066}1.6 GB\u{2069}.", true);
        assert!(v.contains("1.6 GB"), "{v}");
    }
}
