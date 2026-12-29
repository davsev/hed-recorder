//! Who is in a call: the meeting it belongs to in this Mac's Calendar, which also holds the
//! Google, Microsoft and other accounts added to the Mac. Read on this computer, and only
//! after the person turned it on.

#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use super::Call;
use super::rules::plain;

/// What the calendar says about a meeting. Times are in seconds since 1970.
#[derive(Clone, Debug, Default)]
pub struct Event {
    pub title: String,
    /// Names and addresses of everyone invited but the person using Hed.
    pub people: Vec<String>,
    /// Location, web address and description, where the link to the call is.
    pub links: String,
    pub start: f64,
    pub end: f64,
}

/// People join early.
const EARLY: f64 = 10.0 * 60.0;

const SERVICES: &[(&str, &str)] = &[
    ("meet.google.com/", "Google Meet"),
    ("teams.microsoft.com/", "Microsoft Teams"),
    ("teams.live.com/", "Microsoft Teams"),
    ("zoom.us/", "Zoom"),
    ("webex.com/", "Webex"),
    ("app.slack.com/huddle/", "Slack"),
    ("whereby.com/", "Whereby"),
    ("meet.jit.si/", "Jitsi Meet"),
];

/// "abc-defg-hij", which Google Meet shows for a meeting without a name.
pub(super) fn is_code(title: &str) -> bool {
    let parts: Vec<&str> = title.split('-').collect();
    parts.iter().map(|p| p.len()).eq([3, 4, 3])
        && parts
            .iter()
            .all(|p| p.bytes().all(|b| b.is_ascii_lowercase()))
}

fn service(event: &Event) -> Option<&'static str> {
    SERVICES
        .iter()
        .find(|(link, _)| event.links.contains(link))
        .map(|(_, name)| *name)
}

/// Adds what the calendar knows about the call. Leaves the call as it is unless it's clear
/// which event it belongs to: a wrong one could record a call that shouldn't be.
pub fn complete(call: &mut Call, events: &[Event], now: f64) {
    let nearest = |found: &mut dyn Iterator<Item = &Event>| {
        found
            .min_by(|a, b| (a.start - now).abs().total_cmp(&(b.start - now).abs()))
            .cloned()
    };
    let event = match &call.title {
        Some(code) if is_code(code) => {
            nearest(&mut events.iter().filter(|e| e.links.contains(code.as_str())))
        }
        Some(title) => {
            let title = plain(title);
            nearest(&mut events.iter().filter(|e| plain(&e.title) == title))
        }
        None => {
            let mut now_on = events.iter().filter(|e| {
                let here = service(e).is_some_and(|s| s == call.app || !call.certain);
                here && e.start - EARLY <= now && now <= e.end
            });
            now_on.next().filter(|_| now_on.next().is_none()).cloned()
        }
    };
    let Some(event) = event else { return };
    if !call.certain
        && let Some(app) = service(&event)
    {
        call.app = app.into();
        call.certain = true;
    }
    if !event.title.trim().is_empty() && call.title.as_deref().is_none_or(is_code) {
        call.title = Some(event.title);
    }
    call.people = event.people;
}

#[cfg(target_os = "macos")]
pub use mac::{allowed, ask, events, not_asked};

#[cfg(target_os = "macos")]
mod mac {
    use block2::RcBlock;
    use objc2::runtime::{Bool, NSObjectProtocol};
    use objc2::sel;
    use objc2_event_kit::{
        EKAuthorizationStatus, EKEntityType, EKEvent, EKEventStatus, EKEventStore, EKParticipant,
    };
    use objc2_foundation::{NSDate, NSError};

    use super::Event;

    fn status() -> EKAuthorizationStatus {
        // SAFETY: a plain query.
        unsafe { EKEventStore::authorizationStatusForEntityType(EKEntityType::Event) }
    }

    pub fn allowed() -> bool {
        status() == EKAuthorizationStatus::FullAccess
    }

    pub fn not_asked() -> bool {
        status() == EKAuthorizationStatus::NotDetermined
    }

    /// Has macOS ask the person, unless they answered before. `then` may run on any thread.
    pub fn ask(then: impl Fn(bool) + Send + 'static) {
        // SAFETY: the block lives as long as macOS holds on to it, and it keeps the store.
        unsafe {
            let store = EKEventStore::new();
            // Noticing calls needs a newer macOS than this does.
            if !store.respondsToSelector(sel!(requestFullAccessToEventsWithCompletion:)) {
                return then(false);
            }
            let kept = store.clone();
            let block = RcBlock::new(move |granted: Bool, _: *mut NSError| {
                let _ = &kept;
                then(granted.as_bool());
            });
            store.requestFullAccessToEventsWithCompletion(RcBlock::as_ptr(&block));
        }
    }

    /// The events around now, without those that last all day or were called off.
    pub fn events() -> Vec<Event> {
        if !allowed() {
            return Vec::new();
        }
        // SAFETY: the predicate comes from the same store, as eventsMatchingPredicate needs.
        unsafe {
            let store = EKEventStore::new();
            let from = NSDate::dateWithTimeIntervalSinceNow(-2.0 * 3600.0);
            let to = NSDate::dateWithTimeIntervalSinceNow(30.0 * 60.0);
            let near = store.predicateForEventsWithStartDate_endDate_calendars(&from, &to, None);
            store
                .eventsMatchingPredicate(&near)
                .iter()
                .filter(|e| !e.isAllDay() && e.status() != EKEventStatus::Canceled)
                .map(|e| read(&e))
                .collect()
        }
    }

    unsafe fn read(e: &EKEvent) -> Event {
        unsafe {
            let mut people: Vec<String> = Vec::new();
            let mut add = |p: &EKParticipant| {
                if p.isCurrentUser() {
                    return;
                }
                let address = p.URL().absoluteString().map(|u| u.to_string());
                let address = address
                    .as_deref()
                    .and_then(|u| u.strip_prefix("mailto:"))
                    .map(String::from);
                for text in p.name().map(|n| n.to_string()).into_iter().chain(address) {
                    if !people.contains(&text) {
                        people.push(text);
                    }
                }
            };
            if let Some(organizer) = e.organizer() {
                add(&organizer);
            }
            for p in e.attendees().iter().flat_map(|a| a.iter()) {
                add(&p);
            }
            let links = [
                e.location().map(|l| l.to_string()),
                e.URL()
                    .and_then(|u| u.absoluteString())
                    .map(|u| u.to_string()),
                e.notes().map(|n| n.to_string()),
            ];
            Event {
                title: e.title().to_string(),
                people,
                links: links.into_iter().flatten().collect::<Vec<_>>().join("\n"),
                start: e.startDate().timeIntervalSince1970(),
                end: e.endDate().timeIntervalSince1970(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: f64 = 1_000_000.0;

    fn event(title: &str, links: &str, starts_in: f64) -> Event {
        Event {
            title: title.into(),
            people: vec![format!("{title}@acme.com")],
            links: links.into(),
            start: NOW + starts_in * 60.0,
            end: NOW + (starts_in + 30.0) * 60.0,
        }
    }

    fn call(app: &str, title: Option<&str>, certain: bool) -> Call {
        Call {
            app: app.into(),
            title: title.map(String::from),
            people: Vec::new(),
            certain,
            source: "Google Chrome",
        }
    }

    fn completed(mut call: Call, events: &[Event]) -> (String, Option<String>, Vec<String>) {
        complete(&mut call, events, NOW);
        (call.app, call.title, call.people)
    }

    #[test]
    fn finds_the_event_of_a_call() {
        let sync = event("Sync", "https://meet.google.com/abc-defg-hij", 2.0);
        let demo = event("Demo", "join: https://us02web.zoom.us/j/123", -5.0);
        let events = [sync, demo];
        let is = |app: &str, title: &str| {
            (
                app.to_string(),
                Some(title.to_string()),
                vec![format!("{title}@acme.com")],
            )
        };
        let meet = |title| call("Google Meet", title, true);
        assert_eq!(
            completed(meet(Some("abc-defg-hij")), &events),
            is("Google Meet", "Sync")
        );
        assert_eq!(
            completed(meet(Some("Sync")), &events),
            is("Google Meet", "Sync")
        );
        assert_eq!(completed(meet(None), &events), is("Google Meet", "Sync"));
        assert_eq!(
            completed(call("Zoom", None, true), &events),
            is("Zoom", "Demo")
        );
        // A browser on an unknown page, with one meeting going on.
        assert_eq!(
            completed(call("Google Chrome", None, false), &events[..1]),
            is("Google Meet", "Sync")
        );
    }

    #[test]
    fn leaves_a_call_alone_when_its_event_is_not_clear() {
        let link = "https://meet.google.com/abc-defg-hij";
        let events = [
            event("One", link, 0.0),
            event("Two", "https://meet.google.com/xyz-xyzw-xyz", 0.0),
            event("Later", "https://zoom.us/j/1", 25.0),
            event("Lunch", "", 0.0),
        ];
        for c in [
            call("Google Meet", None, true),
            call("Google Meet", Some("qqq-qqqq-qqq"), true),
            call("Google Meet", Some("Something else"), true),
            call("Zoom", None, true),
            call("Slack", None, true),
            call("Google Chrome", None, false),
        ] {
            let before = (c.app.clone(), c.title.clone(), Vec::new());
            assert_eq!(completed(c, &events), before);
        }
    }
}
