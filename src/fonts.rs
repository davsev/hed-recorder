//! IBM Plex, which covers Latin and Hebrew, ahead of egui's own fonts (other scripts, symbols).

use std::sync::Arc;

use egui::{FontData, FontDefinitions, FontFamily, FontId};

#[derive(Clone, Copy, PartialEq)]
pub enum Weight {
    Regular,
    Medium,
    Semi,
    Bold,
}

const FACES: &[(&str, &[u8])] = &[
    (
        "plex",
        include_bytes!("../assets/fonts/IBMPlexSansHebrew-Regular.ttf"),
    ),
    (
        "plex medium",
        include_bytes!("../assets/fonts/IBMPlexSansHebrew-Medium.ttf"),
    ),
    (
        "plex semi",
        include_bytes!("../assets/fonts/IBMPlexSansHebrew-SemiBold.ttf"),
    ),
    (
        "plex bold",
        include_bytes!("../assets/fonts/IBMPlexSansHebrew-Bold.ttf"),
    ),
    (
        "plex mono",
        include_bytes!("../assets/fonts/IBMPlexMono-Regular.ttf"),
    ),
];

pub fn font(size: f32, weight: Weight) -> FontId {
    let family = match weight {
        Weight::Regular => FontFamily::Proportional,
        Weight::Medium => FontFamily::Name("plex medium".into()),
        Weight::Semi => FontFamily::Name("plex semi".into()),
        Weight::Bold => FontFamily::Name("plex bold".into()),
    };
    FontId::new(size, family)
}

pub fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    for (name, bytes) in FACES {
        fonts
            .font_data
            .insert((*name).into(), Arc::new(FontData::from_static(bytes)));
    }
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    let with = |first: &[&str]| -> Vec<String> {
        first
            .iter()
            .map(|s| s.to_string())
            .chain(fallback.iter().cloned())
            .collect()
    };
    fonts
        .families
        .insert(FontFamily::Proportional, with(&["plex"]));
    fonts
        .families
        .insert(FontFamily::Monospace, with(&["plex mono", "plex"]));
    for name in ["plex medium", "plex semi", "plex bold"] {
        fonts
            .families
            .insert(FontFamily::Name(name.into()), with(&[name]));
    }
    ctx.set_fonts(fonts);
}
