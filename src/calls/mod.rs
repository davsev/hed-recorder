//! Notices online meetings: a meeting app or a browser that has the microphone open is on a
//! call. Only which app uses the microphone and its window titles are read, never the audio,
//! and nothing leaves the computer.

pub mod calendar;
pub mod rules;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::bus::{AppEvent, Bus};
use crate::settings::{OnCall, Settings};

#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod platform;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod platform;
#[cfg(target_os = "windows")]
#[path = "windows.rs"]
mod platform;
#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
mod platform {
    pub fn mic_users() -> anyhow::Result<Vec<super::MicUser>> {
        anyhow::bail!("Noticing calls isn't supported on this system")
    }
    pub fn window_titles(_: &super::MicUser) -> Vec<String> {
        Vec::new()
    }
}

/// A program that has the microphone open.
#[derive(Clone, Debug, PartialEq)]
pub struct MicUser {
    /// Bundle id on macOS, program or package name on Windows, program name on Linux.
    pub id: String,
    pub pid: Option<u32>,
}

/// An online meeting going on now.
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    /// What to call it: "Google Meet", "Slack"…
    pub app: String,
    /// The meeting's name or code, when a window title shows it.
    pub title: Option<String>,
    /// Names and addresses of those invited, when the calendar has the meeting.
    pub people: Vec<String>,
    /// A meeting service was recognised. False for a browser on an unknown page, which may be
    /// a call or just a site listening to the microphone.
    pub certain: bool,
    /// The program holding the microphone; tells one call from another.
    source: &'static str,
}

const APPS: &[(&str, &[&str])] = &[
    ("Zoom", &["us.zoom", "zoom"]),
    (
        "Microsoft Teams",
        &[
            "com.microsoft.teams",
            "com.microsoft.teams2",
            "msteams",
            "ms-teams",
            "teams",
            "teams-for-linux",
        ],
    ),
    (
        "Slack",
        &[
            "com.tinyspeck.slackmacgap",
            "com.tinyspeck.slackdesktop",
            "slack",
        ],
    ),
    (
        "Webex",
        &[
            "cisco-systems.spark",
            "com.cisco.webexmeetingsapp",
            "com.webex.meetingmanager",
            "webex",
            "ciscocollabhost",
            "webexmta",
        ],
    ),
    ("Discord", &["com.hnc.discord", "discord"]),
    (
        "FaceTime",
        &["com.apple.facetime", "com.apple.avconferenced"],
    ),
    (
        "WhatsApp",
        &[
            "net.whatsapp.whatsapp",
            "5319275a.whatsappdesktop",
            "whatsapp",
        ],
    ),
    (
        "Telegram",
        &[
            "ru.keepcoder.telegram",
            "com.tdesktop.telegram",
            "org.telegram.desktop",
            "telegram",
            "telegram-desktop",
        ],
    ),
    (
        "Signal",
        &[
            "org.whispersystems.signal-desktop",
            "signal",
            "signal-desktop",
        ],
    ),
    ("GoTo", &["com.logmein.goto", "goto"]),
    ("RingCentral", &["com.ringcentral.glip", "ringcentral"]),
];

const BROWSERS: &[(&str, &[&str])] = &[
    (
        "Google Chrome",
        &["com.google.chrome", "chrome", "google-chrome"],
    ),
    ("Safari", &["com.apple.safari", "com.apple.webkit"]),
    (
        "Microsoft Edge",
        &["com.microsoft.edgemac", "msedge", "microsoft-edge"],
    ),
    (
        "Firefox",
        &[
            "org.mozilla.firefox",
            "firefox",
            "firefox-bin",
            "mozilla.firefox",
        ],
    ),
    ("Brave", &["com.brave.browser", "brave", "brave-browser"]),
    ("Arc", &["company.thebrowser.browser", "arc"]),
    ("Dia", &["company.thebrowser.dia"]),
    ("Opera", &["com.operasoftware.opera", "opera"]),
    (
        "Vivaldi",
        &["com.vivaldi.vivaldi", "vivaldi", "vivaldi-bin"],
    ),
    (
        "Chromium",
        &["org.chromium.chromium", "chromium", "chromium-browser"],
    ),
];

/// Matches a program id, including its helpers (`com.google.Chrome.helper`), its installs
/// (`MSTeams_8wekyb3d8bbwe`) and `.exe`.
fn lookup(table: &[(&'static str, &[&str])], id: &str) -> Option<&'static str> {
    let id = id.to_lowercase();
    let id = id.strip_suffix(".exe").unwrap_or(&id);
    table
        .iter()
        .find(|(_, keys)| {
            keys.iter().any(|k| {
                id.strip_prefix(k)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with(['.', '_']))
            })
        })
        .map(|(name, _)| *name)
}

/// The meeting service a browser window shows, and the meeting's name.
fn web_meeting(title: &str) -> Option<(&'static str, Option<String>)> {
    let page = page_title(title);
    let lower = page.to_lowercase();
    if lower == "meet" || lower.starts_with("google meet") || lower.contains("meet.google.com") {
        return Some(("Google Meet", None));
    }
    for dash in ["Meet - ", "Meet – ", "Meet — "] {
        if let Some(name) = page.strip_prefix(dash) {
            return Some(("Google Meet", clean_name(name)));
        }
    }
    if lower.contains("microsoft teams") {
        return Some(("Microsoft Teams", teams_name(page)));
    }
    if lower.contains("huddle") {
        return Some(("Slack", clean_name(page)));
    }
    [
        ("zoom", "Zoom"),
        ("webex", "Webex"),
        ("jitsi meet", "Jitsi Meet"),
        ("whereby", "Whereby"),
        ("discord", "Discord"),
        ("slack", "Slack"),
    ]
    .iter()
    .find(|(key, _)| {
        lower
            .split(|c: char| !c.is_alphanumeric() && c != ' ')
            .any(|p| {
                let p = p.trim();
                p == *key || p.starts_with(&format!("{key} "))
            })
    })
    .map(|(_, name)| (*name, None))
}

/// Drops the unread count in front and the browser's additions at the end.
fn page_title(title: &str) -> &str {
    // Browsers put invisible direction marks around titles.
    let mark = |c: char| {
        c.is_whitespace()
            || matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
    };
    let mut t = title.trim_matches(mark);
    if let Some(rest) = t.strip_prefix('(')
        && let Some((n, rest)) = rest.split_once(") ")
        && n.trim_end_matches('+').parse::<u32>().is_ok()
    {
        t = rest;
    }
    let mut end = t.len();
    for sep in [" - ", " – ", " — "] {
        for (at, _) in t.match_indices(sep) {
            let rest = &t[at + sep.len()..];
            let added = BROWSERS.iter().any(|(b, _)| rest.starts_with(b))
                || [
                    "Camera ",
                    "Microphone ",
                    "Audio playing",
                    "Audio muted",
                    "Mozilla Firefox",
                    "High memory usage",
                ]
                .iter()
                .any(|a| rest.starts_with(a));
            if added {
                end = end.min(at);
            }
        }
    }
    t[..end].trim_matches(mark)
}

fn clean_name(name: &str) -> Option<String> {
    let name = name.trim();
    (!name.is_empty()).then(|| name.chars().take(120).collect())
}

/// "Weekly sync | Microsoft Teams" is a meeting; "Chat | Dana | Microsoft Teams" is not.
fn teams_name(title: &str) -> Option<String> {
    let mut parts = title.split('|').map(str::trim);
    let name = parts.next()?;
    let only = parts.next()?.starts_with("Microsoft Teams");
    let nav = [
        "Activity",
        "Chat",
        "Teams",
        "Calendar",
        "Calls",
        "Files",
        "Microsoft Teams",
    ];
    (only && !nav.contains(&name))
        .then(|| clean_name(name))
        .flatten()
}

/// Works out whether a program using the microphone is on a call, and which.
fn identify(id: &str, titles: impl FnOnce() -> Vec<String>) -> Option<Call> {
    if let Some(app) = lookup(APPS, id) {
        let title = match app {
            "Microsoft Teams" => titles().iter().find_map(|t| teams_name(t)),
            "Slack" => titles()
                .iter()
                .find(|t| t.to_lowercase().contains("huddle"))
                .and_then(|t| clean_name(t)),
            _ => None,
        };
        return Some(Call {
            app: app.into(),
            title,
            people: Vec::new(),
            certain: true,
            source: app,
        });
    }
    let browser = lookup(BROWSERS, id)?;
    // A window that names its meeting beats one that only names the service.
    let found = titles()
        .iter()
        .filter_map(|t| web_meeting(t))
        .max_by_key(|(app, name)| (name.is_some(), *app == "Google Meet"));
    Some(match found {
        Some((app, title)) => Call {
            app: app.into(),
            title,
            people: Vec::new(),
            certain: true,
            source: browser,
        },
        None => Call {
            app: browser.into(),
            title: None,
            people: Vec::new(),
            certain: false,
            source: browser,
        },
    })
}

/// The calls going on now, recognised ones first.
fn current() -> anyhow::Result<Vec<Call>> {
    let own = std::process::id();
    let mut calls: Vec<Call> = platform::mic_users()?
        .iter()
        .filter(|u| u.pid != Some(own))
        .filter_map(|u| identify(&u.id, || platform::window_titles(u)))
        .collect();
    calls.sort_by_key(|c| !c.certain);
    Ok(calls)
}

/// What `hed detect` prints.
pub fn report() -> anyhow::Result<String> {
    use std::fmt::Write as _;
    let mut out = String::new();
    let users = platform::mic_users()?;
    if users.is_empty() {
        out.push_str("No program is using the microphone.\n");
    }
    for u in &users {
        let what = match identify(&u.id, || platform::window_titles(u)) {
            Some(c) => format!(
                "call in {}{}",
                c.app,
                c.title.map(|t| format!(": {t}")).unwrap_or_default()
            ),
            None => "not a meeting app".into(),
        };
        let _ = writeln!(out, "{}  {what}", u.id);
    }
    Ok(out)
}

/// A short use of the microphone, such as a settings page testing it, isn't a call.
const STARTS_AFTER: Duration = Duration::from_secs(3);
/// Apps let go of the microphone for a moment when switching headsets.
const ENDS_AFTER: Duration = Duration::from_secs(10);

/// Turns repeated looks at the microphone into "a call started" and "the call ended".
#[derive(Default)]
struct Tracker {
    candidate: Option<(&'static str, Instant)>,
    active: Option<(Call, Instant)>,
}

impl Tracker {
    /// Returns the new state when it changed: `Some(None)` means the call ended.
    fn update(&mut self, seen: Vec<Call>, now: Instant) -> Option<Option<Call>> {
        if let Some((call, last)) = &mut self.active {
            if let Some(new) = seen.into_iter().find(|c| c.source == call.source) {
                *last = now;
                // Switching tabs hides the meeting's title, so only learn more, never less.
                let better = (new.certain && !call.certain)
                    || (new.app == call.app
                        && new.title.as_deref().is_some_and(|t| !calendar::is_code(t))
                        && call.title.as_deref().is_none_or(calendar::is_code))
                    || (new.app == call.app && new.title.is_some() && call.title.is_none());
                if better {
                    *call = new;
                    return Some(Some(call.clone()));
                }
            } else if now.duration_since(*last) >= ENDS_AFTER {
                self.active = None;
                return Some(None);
            }
            return None;
        }
        // Keep waiting on the same program while it still has the microphone.
        let call = match self.candidate {
            Some((source, _)) if seen.iter().any(|c| c.source == source) => {
                seen.into_iter().find(|c| c.source == source)
            }
            _ => {
                self.candidate = seen.first().map(|c| (c.source, now));
                seen.into_iter().next()
            }
        }?;
        let (_, since) = self.candidate?;
        if now.duration_since(since) < STARTS_AFTER {
            return None;
        }
        self.candidate = None;
        self.active = Some((call.clone(), now));
        Some(Some(call))
    }
}

/// Whether the system lets Hed read the titles of other apps' windows.
fn titles_allowed() -> bool {
    #[cfg(target_os = "macos")]
    return platform::titles_allowed();
    #[cfg(not(target_os = "macos"))]
    true
}

/// Asks the person for that, which only macOS needs.
pub fn ask_for_titles() {
    #[cfg(target_os = "macos")]
    std::thread::spawn(platform::ask_for_titles);
}

fn look_up(call: &mut Call) {
    #[cfg(target_os = "macos")]
    calendar::complete(
        call,
        &calendar::events(),
        chrono::Local::now().timestamp() as f64,
    );
    #[cfg(not(target_os = "macos"))]
    let _ = call;
}

/// Watches for calls in the background for as long as the app runs.
pub fn watch(settings: Arc<Mutex<Settings>>, bus: Bus) {
    let run = move || {
        let mut tracker = Tracker::default();
        let mut problem = None;
        let mut titles = true;
        loop {
            if titles != titles_allowed() {
                titles = !titles;
                bus.send(AppEvent::TitlesAllowed(titles));
            }
            let (off, use_calendar) = settings.lock().map_or((false, false), |s| {
                let off = s.on_call == OnCall::Nothing && s.record_always.is_empty();
                (off, s.use_calendar)
            });
            if off {
                if tracker.active.is_some() {
                    bus.send(AppEvent::Call(None));
                }
                tracker = Tracker::default();
            } else {
                match current() {
                    Ok(seen) => {
                        if problem.take().is_some() {
                            bus.send(AppEvent::CallsUnavailable(None));
                        }
                        if let Some(mut change) = tracker.update(seen, Instant::now()) {
                            if use_calendar && let Some(call) = &mut change {
                                look_up(call);
                            }
                            bus.send(AppEvent::Call(change));
                        }
                    }
                    Err(e) => {
                        let text = format!("{e:#}");
                        if problem.as_ref() != Some(&text) {
                            bus.send(AppEvent::CallsUnavailable(Some(text.clone())));
                            problem = Some(text);
                        }
                    }
                }
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    };
    if let Err(e) = std::thread::Builder::new().name("calls".into()).spawn(run) {
        log::warn!("not watching for calls: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(id: &str, titles: &[&str]) -> Option<Call> {
        identify(id, || titles.iter().map(|t| t.to_string()).collect())
    }

    fn found(id: &str, titles: &[&str]) -> (String, Option<String>, bool) {
        let c = seen(id, titles).expect("a call");
        (c.app, c.title, c.certain)
    }

    #[test]
    fn knows_meeting_apps_on_every_system() {
        for (id, app) in [
            ("us.zoom.xos", "Zoom"),
            ("Zoom.exe", "Zoom"),
            ("com.tinyspeck.slackmacgap.helper", "Slack"),
            ("slack.exe", "Slack"),
            ("com.microsoft.teams2", "Microsoft Teams"),
            ("MSTeams_8wekyb3d8bbwe", "Microsoft Teams"),
            ("com.apple.avconferenced", "FaceTime"),
        ] {
            assert_eq!(found(id, &[]), (app.into(), None, true), "{id}");
        }
        for id in [
            "com.apple.VoiceMemos",
            "app.hed.Hed",
            "obs64.exe",
            "zoomify",
            "arcade.exe",
        ] {
            assert_eq!(seen(id, &[]), None, "{id}");
        }
    }

    #[test]
    fn finds_meet_in_a_browser() {
        let chrome = "com.google.Chrome.helper";
        let meet = |t: &str| ("Google Meet".to_string(), Some(t.to_string()), true);
        assert_eq!(
            found(
                chrome,
                &[
                    "Inbox - Google Chrome",
                    "Meet - Weekly sync - Google Chrome"
                ]
            ),
            meet("Weekly sync")
        );
        assert_eq!(
            found(
                chrome,
                &["Meet – abc-defg-hij - Camera and microphone recording - Google Chrome – Dana"]
            ),
            meet("abc-defg-hij")
        );
        assert_eq!(
            found("firefox.exe", &["Meet – פגישת צוות — Mozilla Firefox"]),
            meet("פגישת צוות")
        );
        assert_eq!(
            found("chrome.exe", &["\u{200e}Meet - Q1 - plan - Google Chrome"]),
            meet("Q1 - plan")
        );
        // The meeting is in a tab behind another one.
        assert_eq!(
            found(chrome, &["Inbox - Google Chrome"]),
            ("Google Chrome".into(), None, false)
        );
        assert!(!found(chrome, &["Meet the team - Google Chrome"]).2);
        assert!(!found(chrome, &["Zoomed-in maps - Google Chrome"]).2);
    }

    #[test]
    fn finds_other_services_in_a_browser() {
        assert_eq!(
            found(
                "msedge.exe",
                &["(2) Budget | Microsoft Teams - Microsoft Edge"]
            ),
            ("Microsoft Teams".into(), Some("Budget".into()), true)
        );
        assert_eq!(
            found(
                "msedge.exe",
                &["Chat | Dana | Microsoft Teams - Microsoft Edge"]
            )
            .1,
            None
        );
        assert_eq!(found("chrome", &["Zoom Meeting - Google Chrome"]).0, "Zoom");
    }

    #[test]
    fn a_call_starts_and_ends_once() {
        let t0 = Instant::now();
        let at = |s| t0 + Duration::from_secs(s);
        let plain = || seen("chrome", &[]).into_iter().collect::<Vec<_>>();
        let named = || {
            seen("chrome", &["Meet - Sync"])
                .into_iter()
                .collect::<Vec<_>>()
        };
        let mut t = Tracker::default();
        assert_eq!(t.update(plain(), at(0)), None);
        assert_eq!(t.update(vec![], at(2)), None, "too short to be a call");
        assert_eq!(t.update(plain(), at(4)), None);
        assert_eq!(t.update(plain(), at(8)), Some(plain().pop()));
        assert_eq!(
            t.update(named(), at(10)),
            Some(named().pop()),
            "learned its name"
        );
        assert_eq!(t.update(plain(), at(12)), None, "another tab in front");
        assert_eq!(t.update(vec![], at(14)), None);
        assert_eq!(
            t.update(plain(), at(18)),
            None,
            "back after a headset switch"
        );
        assert_eq!(t.update(vec![], at(20)), None);
        assert_eq!(t.update(vec![], at(29)), Some(None));
        assert_eq!(t.update(vec![], at(40)), None);
    }

    /// Runs the real query on each system CI builds for; the answer depends on the machine.
    #[test]
    fn asks_the_system() {
        match platform::mic_users() {
            Ok(users) => users.iter().for_each(|u| drop(platform::window_titles(u))),
            // CI's Linux machines have no sound server.
            Err(_) if cfg!(target_os = "linux") => {}
            Err(e) => panic!("{e:#}"),
        }
    }
}
