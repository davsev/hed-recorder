//! Meetings on disk: one folder per meeting with `meeting.json`, `notes.md` and the audio.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Speaker {
    /// The microphone: the person using Hed.
    Me,
    /// Computer audio: everyone else on the call.
    Them,
}

impl Speaker {
    pub fn label(self) -> &'static str {
        match self {
            Speaker::Me => "Me",
            Speaker::Them => "Them",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Segment {
    pub start_ms: u64,
    pub end_ms: u64,
    pub speaker: Speaker,
    pub text: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Meeting {
    pub id: String,
    pub title: String,
    pub created: DateTime<Local>,
    /// The online meeting it was recorded from: "Google Meet", "Slack"…
    #[serde(default)]
    pub call_app: Option<String>,
    /// That meeting's own name or code, when it was visible. The same for each repeat.
    #[serde(default)]
    pub call_title: Option<String>,
    #[serde(default)]
    pub duration_secs: u64,
    /// What the person typed during the meeting.
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub transcript: Vec<Segment>,
    /// AI-written notes, in Markdown.
    #[serde(default)]
    pub enhanced: Option<String>,
    /// Questions asked about this meeting and their answers.
    #[serde(default)]
    pub qa: Vec<(String, String)>,
}

impl Meeting {
    pub fn new() -> Self {
        let created = Local::now();
        Self {
            id: created.format("%Y-%m-%d_%H-%M-%S").to_string(),
            title: format!("Meeting {}", created.format("%b %-d, %H:%M")),
            created,
            call_app: None,
            call_title: None,
            duration_secs: 0,
            notes: String::new(),
            transcript: Vec::new(),
            enhanced: None,
            qa: Vec::new(),
        }
    }

    /// Notes which online meeting this is, and names it after the meeting unless the person
    /// already renamed it.
    pub fn set_call(&mut self, app: &str, title: Option<&str>) {
        let when = self.created.format("%b %-d, %H:%M");
        let auto = |app: Option<&str>, title: Option<&str>| {
            title.map_or_else(
                || format!("{} {when}", app.unwrap_or("Meeting")),
                String::from,
            )
        };
        if self.title == auto(self.call_app.as_deref(), self.call_title.as_deref()) {
            self.title = auto(Some(app), title);
        }
        self.call_app = Some(app.into());
        self.call_title = title.map(String::from);
    }

    pub fn dir(&self, root: &Path) -> PathBuf {
        root.join(&self.id)
    }

    /// Adds a segment, keeping the transcript in time order.
    pub fn add_segment(&mut self, segment: Segment) {
        let at = self
            .transcript
            .partition_point(|s| s.start_ms <= segment.start_ms);
        self.transcript.insert(at, segment);
    }

    /// The transcript as plain text, one line per turn, with the microphone's copies of what
    /// the speakers played left out.
    pub fn transcript_text(&self) -> String {
        let mut out = String::new();
        let mut last: Option<Speaker> = None;
        for s in clean_transcript(&self.transcript) {
            if last == Some(s.speaker) {
                out.push(' ');
            } else {
                if !out.is_empty() {
                    out.push('\n');
                }
                out.push_str(&format!("[{}] {}: ", fmt_ms(s.start_ms), s.speaker.label()));
                last = Some(s.speaker);
            }
            out.push_str(s.text.trim());
        }
        out
    }

    /// The whole meeting as one Markdown document.
    pub fn to_markdown(&self) -> String {
        let mut md = format!(
            "# {}\n\n_{}, {} min_\n\n",
            self.title,
            self.created.format("%A %B %-d, %Y %H:%M"),
            self.duration_secs.div_ceil(60)
        );
        if let Some(e) = &self.enhanced {
            md.push_str(e.trim());
            md.push_str("\n\n");
        }
        if !self.notes.trim().is_empty() {
            md.push_str("## My notes\n\n");
            md.push_str(self.notes.trim());
            md.push_str("\n\n");
        }
        if !self.transcript.is_empty() {
            md.push_str("## Transcript\n\n");
            for line in self.transcript_text().lines() {
                md.push_str(line);
                md.push_str("  \n");
            }
        }
        md
    }

    pub fn save(&self, root: &Path) -> anyhow::Result<()> {
        let dir = self.dir(root);
        std::fs::create_dir_all(&dir)?;
        let tmp = dir.join("meeting.json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        std::fs::rename(&tmp, dir.join("meeting.json"))?;
        std::fs::write(dir.join("notes.md"), self.to_markdown())?;
        Ok(())
    }

    pub fn load(root: &Path, id: &str) -> anyhow::Result<Self> {
        let text = std::fs::read_to_string(root.join(id).join("meeting.json"))?;
        Ok(serde_json::from_str(&text)?)
    }
}

/// Lists saved meetings, newest first.
pub fn list(root: &Path) -> Vec<Meeting> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut out: Vec<Meeting> = entries
        .flatten()
        .filter_map(|e| Meeting::load(root, &e.file_name().to_string_lossy()).ok())
        .collect();
    out.sort_by_key(|m| std::cmp::Reverse(m.created));
    out
}

pub fn fmt_ms(ms: u64) -> String {
    let s = ms / 1000;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}

fn words(text: &str) -> std::collections::HashSet<String> {
    text.split_whitespace()
        .map(|w| {
            w.chars()
                .filter(|c| c.is_alphanumeric())
                .flat_map(char::to_lowercase)
                .collect::<String>()
        })
        .filter(|w| !w.is_empty())
        .collect()
}

/// Without headphones the microphone also hears the other people. Drops a "Me" segment when
/// it overlaps in time with a "Them" segment that says mostly the same words.
pub fn clean_transcript(segments: &[Segment]) -> Vec<&Segment> {
    const SLACK_MS: u64 = 3000;
    segments
        .iter()
        .filter(|me| {
            if me.speaker != Speaker::Me {
                return true;
            }
            let mine = words(&me.text);
            if mine.is_empty() {
                return false;
            }
            !segments.iter().any(|them| {
                them.speaker == Speaker::Them
                    && them.start_ms <= me.end_ms + SLACK_MS
                    && me.start_ms <= them.end_ms + SLACK_MS
                    && {
                        let theirs = words(&them.text);
                        let shared = mine.intersection(&theirs).count();
                        shared * 10 >= mine.len() * 6
                    }
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(start: u64, speaker: Speaker, text: &str) -> Segment {
        Segment {
            start_ms: start,
            end_ms: start + 3000,
            speaker,
            text: text.into(),
        }
    }

    #[test]
    fn echo_of_the_speakers_is_dropped_but_own_words_stay() {
        let segs = vec![
            seg(1000, Speaker::Them, "Can you send the report by Friday?"),
            seg(1500, Speaker::Me, "can you send the report by friday"),
            seg(5000, Speaker::Me, "Sure, I will send it Thursday."),
        ];
        let kept = clean_transcript(&segs);
        assert_eq!(kept.len(), 2);
        assert!(kept.iter().any(|s| s.text.starts_with("Sure")));
        assert!(
            kept.iter()
                .all(|s| s.text != "can you send the report by friday")
        );
    }

    #[test]
    fn a_call_names_the_meeting_until_the_person_does() {
        let mut m = Meeting::new();
        m.set_call("Google Meet", None);
        assert!(m.title.starts_with("Google Meet "), "{}", m.title);
        m.set_call("Google Meet", Some("Weekly sync"));
        assert_eq!(m.title, "Weekly sync");
        m.title = "Mine".into();
        m.set_call("Google Meet", Some("Other"));
        assert_eq!(m.title, "Mine");
        assert_eq!(m.call_title.as_deref(), Some("Other"));
    }

    #[test]
    fn same_words_far_apart_in_time_are_kept() {
        let segs = vec![
            seg(1000, Speaker::Them, "Sounds good"),
            seg(60_000, Speaker::Me, "Sounds good"),
        ];
        assert_eq!(clean_transcript(&segs).len(), 2);
    }

    #[test]
    fn segments_stay_in_time_order_and_turns_merge() {
        let mut m = Meeting::new();
        m.add_segment(seg(9000, Speaker::Them, "third"));
        m.add_segment(seg(1000, Speaker::Me, "first"));
        m.add_segment(seg(4000, Speaker::Me, "second"));
        let text = m.transcript_text();
        let first = text.find("first").unwrap();
        let second = text.find("second").unwrap();
        let third = text.find("third").unwrap();
        assert!(first < second && second < third);
        assert_eq!(text.lines().count(), 2, "{text}");
    }

    #[test]
    fn meeting_round_trips_through_disk() {
        let root = std::env::temp_dir().join(format!("hed-test-{}", std::process::id()));
        let mut m = Meeting::new();
        m.notes = "budget".into();
        m.add_segment(seg(0, Speaker::Them, "hello"));
        m.save(&root).unwrap();
        let listed = list(&root);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].notes, "budget");
        assert!(root.join(&m.id).join("notes.md").exists());
        std::fs::remove_dir_all(&root).ok();
    }
}
