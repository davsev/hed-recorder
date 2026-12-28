//! The interface language: English or Hebrew. Each text is written once in both, side by side.

use std::sync::atomic::{AtomicBool, Ordering};

use chrono::{DateTime, Datelike, Local};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Lang {
    English,
    Hebrew,
}

impl Lang {
    /// The computer's own language, when Hed speaks it.
    pub fn of_computer() -> Self {
        let hebrew = sys_locale::get_locale().is_some_and(|l| {
            ["he", "iw"].contains(&l.to_lowercase().split(['-', '_']).next().unwrap_or(""))
        });
        if hebrew { Lang::Hebrew } else { Lang::English }
    }
}

static HEBREW: AtomicBool = AtomicBool::new(false);

pub fn set(lang: Lang) {
    HEBREW.store(lang == Lang::Hebrew, Ordering::Relaxed);
}

/// Whether the interface is in Hebrew, and so laid out right to left.
pub fn rtl() -> bool {
    HEBREW.load(Ordering::Relaxed)
}

/// The text for the current interface language.
pub fn t(english: &'static str, hebrew: &'static str) -> &'static str {
    if rtl() { hebrew } else { english }
}

/// `format!` in the current interface language: `tr!("Hello {name}", "שלום {name}")`.
#[macro_export]
macro_rules! tr {
    ($en:literal, $he:literal $(, $($arg:tt)*)?) => {
        if $crate::lang::rtl() { format!($he $(, $($arg)*)?) } else { format!($en $(, $($arg)*)?) }
    };
}

const MONTHS: [&str; 12] = [
    "ינואר",
    "פברואר",
    "מרץ",
    "אפריל",
    "מאי",
    "יוני",
    "יולי",
    "אוגוסט",
    "ספטמבר",
    "אוקטובר",
    "נובמבר",
    "דצמבר",
];
const DAYS: [&str; 7] = ["ראשון", "שני", "שלישי", "רביעי", "חמישי", "שישי", "שבת"];

/// "Dec 28, 16:24"
pub fn date_time(at: &DateTime<Local>) -> String {
    if rtl() {
        format!(
            "{} ב{}, {}",
            at.day(),
            MONTHS[at.month0() as usize],
            at.format("%H:%M")
        )
    } else {
        at.format("%b %-d, %H:%M").to_string()
    }
}

/// "Monday, Dec 28"
pub fn day(at: &DateTime<Local>) -> String {
    if rtl() {
        let day = DAYS[at.weekday().num_days_from_sunday() as usize];
        format!("יום {day}, {} ב{}", at.day(), MONTHS[at.month0() as usize])
    } else {
        at.format("%A, %b %-d").to_string()
    }
}
