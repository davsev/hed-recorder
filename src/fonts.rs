//! Fonts beyond egui's built-in ones: Hebrew, so Hebrew meetings don't show as boxes.

use std::sync::Arc;

const HEBREW: &[u8] = include_bytes!("../assets/fonts/NotoSansHebrew-Regular.ttf");

pub fn install(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts
        .font_data
        .insert("NotoSansHebrew".into(), Arc::new(egui::FontData::from_static(HEBREW)));
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        if let Some(list) = fonts.families.get_mut(&family) {
            // Right after the main font, ahead of the emoji fallbacks.
            let at = 1.min(list.len());
            list.insert(at, "NotoSansHebrew".into());
        }
    }
    ctx.set_fonts(fonts);
}
