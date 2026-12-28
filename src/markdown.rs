//! Draws the notes' Markdown: headings, bullets, bold, and to-do boxes you can tick.

use egui::{RichText, Ui};

/// Shows `text`; ticking a to-do box edits it. Returns true when it changed.
pub fn show(ui: &mut Ui, text: &mut String) -> bool {
    let mut toggle: Option<usize> = None;
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        let line = line.trim_end_matches(['\n', '\r']);
        let indent = line.len() - line.trim_start().len();
        let trimmed = line.trim_start();
        if trimmed.is_empty() {
            ui.add_space(4.0);
            continue;
        }
        if let Some((level, rest)) = heading(trimmed) {
            let size = match level {
                1 => 22.0,
                2 => 18.0,
                _ => 15.5,
            };
            ui.add_space(if level <= 2 { 8.0 } else { 4.0 });
            if crate::bidi::has_rtl(rest) {
                let color = ui.visuals().strong_text_color();
                crate::bidi::label(ui, &strip_bold(rest), egui::FontId::proportional(size), color);
            } else {
                ui.label(RichText::new(strip_bold(rest)).size(size).strong());
            }
            continue;
        }
        if crate::bidi::has_rtl(trimmed) && todo(trimmed).is_none() {
            let text = match trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* ")) {
                Some(rest) => format!("• {}", strip_bold(rest)),
                None => strip_bold(trimmed),
            };
            let body = egui::TextStyle::Body.resolve(ui.style());
            crate::bidi::label(ui, &text, body, ui.visuals().text_color());
            continue;
        }
        let row = |ui: &mut Ui, body: &mut dyn FnMut(&mut Ui)| {
            if crate::bidi::has_rtl(trimmed) {
                let size = egui::vec2(ui.available_width(), 0.0);
                ui.allocate_ui_with_layout(size, egui::Layout::right_to_left(egui::Align::Center), body);
            } else {
                ui.horizontal_wrapped(body);
            }
        };
        row(ui, &mut |ui| {
            ui.add_space(indent as f32 * 6.0);
            if let Some((done, rest)) = todo(trimmed) {
                let mut checked = done;
                if ui.checkbox(&mut checked, "").changed() {
                    // The box is at "- [" + 1, counted from the line start.
                    toggle = Some(start + indent + 3);
                }
                inline(ui, rest, done);
            } else if let Some(rest) = trimmed
                .strip_prefix("- ")
                .or_else(|| trimmed.strip_prefix("* "))
            {
                ui.label("•");
                inline(ui, rest, false);
            } else {
                inline(ui, trimmed, false);
            }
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

fn inline(ui: &mut Ui, text: &str, done: bool) {
    if crate::bidi::has_rtl(text) {
        let body = egui::TextStyle::Body.resolve(ui.style());
        let color = if done { ui.visuals().weak_text_color() } else { ui.visuals().text_color() };
        ui.label(crate::bidi::line(ui, &strip_bold(text), body, color));
        return;
    }
    let mut job = egui::text::LayoutJob::default();
    let style = ui.style();
    for (i, part) in text.split("**").enumerate() {
        let mut rt = RichText::new(part);
        if i % 2 == 1 {
            rt = rt.strong();
        }
        if done {
            rt = rt.strikethrough().weak();
        }
        rt.append_to(
            &mut job,
            style,
            egui::FontSelection::Default,
            egui::Align::Center,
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
