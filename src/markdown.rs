//! Draws the notes' Markdown: headings, bullets, bold, and to-do boxes you can tick.

use egui::text::{LayoutJob, TextFormat};
use egui::{Align, Color32, FontId, Layout, Sense, Ui, vec2};

use crate::bidi;
use crate::ui::{self, Weight, font};

/// Shows `text`; ticking a to-do box edits it. Returns true when it changed.
pub fn show(ui: &mut Ui, text: &mut String) -> bool {
    let mut toggle: Option<usize> = None;
    let mut offset = 0;
    let body = font(16.0, Weight::Regular);
    ui.spacing_mut().item_spacing.y = 6.0;
    for line in text.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        let line = line.trim_end_matches(['\n', '\r']);
        let indent = line.len() - line.trim_start().len();
        let line = line.trim_start();
        if line.is_empty() {
            ui.add_space(4.0);
            continue;
        }
        if let Some((level, rest)) = heading(line) {
            ui.add_space(10.0);
            let size = if level == 1 { 20.0 } else { 17.0 };
            bidi::label(ui, &strip_bold(rest), font(size, Weight::Semi), ui::TEXT);
            continue;
        }
        let task = todo(line);
        let item = task.or_else(|| {
            let rest = line
                .strip_prefix("- ")
                .or_else(|| line.strip_prefix("* "))?;
            Some((false, rest))
        });
        let Some((done, rest)) = item else {
            inline(ui, line, body.clone(), ui::BODY);
            continue;
        };
        // The mark goes where the item starts reading.
        let layout = if bidi::is_rtl(rest) {
            Layout::right_to_left(Align::TOP)
        } else {
            Layout::left_to_right(Align::TOP)
        };
        let size = vec2(ui.available_width(), 0.0);
        ui.allocate_ui_with_layout(size, layout, |ui| {
            ui.add_space(indent as f32 * 8.0);
            if task.is_some() {
                let mut checked = done;
                if ui::checkbox(ui, &mut checked, rest).changed() {
                    // The mark is after "- [", counted from the line start.
                    toggle = Some(start + indent + 3);
                }
                ui.add_space(2.0);
            } else {
                let (dot, _) = ui.allocate_exact_size(vec2(12.0, 24.0), Sense::hover());
                ui.painter().circle_filled(dot.center(), 2.5, ui::MUTED);
            }
            let layout = Layout::top_down(if bidi::is_rtl(rest) {
                Align::RIGHT
            } else {
                Align::LEFT
            });
            ui.with_layout(layout, |ui| {
                if task.is_some() {
                    // Lines up with the box.
                    ui.add_space(3.0);
                }
                inline(
                    ui,
                    rest,
                    body.clone(),
                    if done { ui::MUTED } else { ui::BODY },
                );
            });
        });
    }
    if let Some(at) = toggle {
        let new = if text[at..].starts_with(' ') {
            "x"
        } else {
            " "
        };
        text.replace_range(at..at + 1, new);
        return true;
    }
    false
}

fn heading(line: &str) -> Option<(usize, &str)> {
    let level = line.chars().take_while(|c| *c == '#').count();
    (1..=6)
        .contains(&level)
        .then(|| line[level..].strip_prefix(' '))
        .flatten()
        .map(|r| (level, r))
}

/// `- [ ] task` or `- [x] task`.
fn todo(line: &str) -> Option<(bool, &str)> {
    let rest = line
        .strip_prefix("- [")
        .or_else(|| line.strip_prefix("* ["))?;
    let mut chars = rest.chars();
    let mark = chars.next()?;
    let rest = chars.as_str().strip_prefix("] ")?;
    match mark {
        ' ' => Some((false, rest)),
        'x' | 'X' => Some((true, rest)),
        _ => None,
    }
}

fn strip_bold(text: &str) -> String {
    text.replace("**", "")
}

/// Text with **bold** parts. Bold is left out of right-to-left text, whose words are
/// drawn one by one.
fn inline(ui: &mut Ui, text: &str, face: FontId, color: Color32) {
    if bidi::has_rtl(text) || !text.contains("**") {
        bidi::label(ui, &strip_bold(text), face, color);
        return;
    }
    let mut job = LayoutJob::default();
    for (i, part) in text.split("**").enumerate() {
        let (weight, color) = if i % 2 == 1 {
            (Weight::Semi, ui::TEXT)
        } else {
            (Weight::Regular, color)
        };
        job.append(
            part,
            0.0,
            TextFormat::simple(font(face.size, weight), color),
        );
    }
    job.wrap.max_width = ui.available_width();
    ui.label(job);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn todos_and_headings_are_recognised() {
        assert_eq!(
            todo("- [ ] Ana: send report"),
            Some((false, "Ana: send report"))
        );
        assert_eq!(todo("- [x] done"), Some((true, "done")));
        assert_eq!(todo("- plain bullet"), None);
        assert_eq!(heading("## Summary"), Some((2, "Summary")));
        assert_eq!(heading("#hashtag"), None);
    }
}
