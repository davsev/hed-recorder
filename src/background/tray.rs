//! The icon in the menu bar (macOS) or the notification area (Windows).

use std::sync::Arc;

use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};
#[cfg(target_os = "windows")]
use tray_icon::{MouseButton, MouseButtonState, TrayIconEvent};

use super::{Ask, ask};
use crate::lang::{rtl, t};

pub struct Tray {
    icon: TrayIcon,
    open: MenuItem,
    record: MenuItem,
    quit: MenuItem,
    /// Recording, and in Hebrew: what the texts are for now.
    shown: Option<(bool, bool)>,
}

impl Tray {
    /// Call on the main thread, once the app has started.
    pub fn new() -> Option<Self> {
        match Self::build() {
            Ok(tray) => Some(tray),
            Err(e) => {
                log::warn!("no menu bar icon: {e:#}");
                None
            }
        }
    }

    fn build() -> anyhow::Result<Self> {
        let png: &[u8] = if cfg!(target_os = "macos") {
            include_bytes!("../../assets/icon/menu-bar.png")
        } else {
            include_bytes!("../../assets/icon/hed.png")
        };
        let image = eframe::icon_data::from_png_bytes(png)?;
        let image = Icon::from_rgba(image.rgba, image.width, image.height)?;
        let item = |id: &str| MenuItem::with_id(id, "", true, None);
        let (open, record, quit) = (item("open"), item("record"), item("quit"));
        let line = PredefinedMenuItem::separator();
        let menu = Menu::with_items(&[&open, &record, &line, &quit])?;
        let builder = TrayIconBuilder::new();
        // macOS draws it black or white to suit the menu bar.
        #[cfg(target_os = "macos")]
        let builder = builder.with_icon_templated(image);
        #[cfg(not(target_os = "macos"))]
        let builder = builder.with_icon(image);
        let icon = builder
            .with_tooltip("Hed")
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(cfg!(target_os = "macos"))
            .build()?;
        MenuEvent::set_event_handler(Some(Arc::new(|event: MenuEvent| match event.id.as_ref() {
            "open" => ask(Ask::Show),
            "record" => ask(Ask::Record),
            "quit" => ask(Ask::Quit),
            _ => {}
        })));
        // On macOS a click opens the menu instead.
        #[cfg(target_os = "windows")]
        TrayIconEvent::set_event_handler(Some(|event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                ask(Ask::Show);
            }
        }));
        Ok(Self {
            icon,
            open,
            record,
            quit,
            shown: None,
        })
    }

    /// Keeps the texts right. The icon always shows when Hed is recording.
    pub fn update(&mut self, recording: bool) {
        if self.shown == Some((recording, rtl())) {
            return;
        }
        self.shown = Some((recording, rtl()));
        self.open.set_text(t("Open Hed", "פתיחת Hed"));
        self.record.set_text(if recording {
            t("Stop recording", "עצירת ההקלטה")
        } else {
            t("New meeting", "פגישה חדשה")
        });
        self.quit.set_text(t("Quit Hed", "יציאה מ-Hed"));
        let _ = self.icon.set_tooltip(Some(if recording {
            t("Hed is recording", "Hed מקליט")
        } else {
            "Hed"
        }));
        #[cfg(target_os = "macos")]
        self.icon.set_title(Some(if recording { "●" } else { "" }));
    }
}
