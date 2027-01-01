//! Meetings on disk: one folder per meeting with `meeting.json`, `notes.md` and, until
//! it is transcribed, the audio.
//! Meetings of a series (a recurring meeting) sit together in a folder named after it.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

use crate::calls::calendar::is_code;
use crate::dictionary::{self, Entry};
use crate::lang::{date_time, t};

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
    /// The summary is still to be written without anyone asking for it.
    #[serde(default)]
    pub summary_due: bool,
    /// Questions asked about this meeting and their answers.
    #[serde(default)]
    pub qa: Vec<(String, String)>,
    /// The recurring meeting this belongs to, such as "Weekly sync".
    #[serde(default)]
    pub series: Option<String>,
    /// Keep a copy of the notes and transcript in the person's Google Drive.
    #[serde(default)]
    pub drive: bool,
    /// Fingerprint of what was last uploaded, to tell whether the copy is up to date.
    #[serde(default)]
    pub drive_hash: Option<String>,
    #[serde(default)]
    pub drive_link: Option<String>,
    /// Delete the audio once it is transcribed. False for meetings from before Hed did that:
    /// their audio stays until the person deletes it.
    #[serde(default)]
    pub drop_audio: bool,
    /// All of the audio went through the speech model.
    #[serde(default)]
    pub transcribed: bool,
    /// The folder this meeting is in now, relative to the data folder: empty, or a series
    /// folder. It catches up with `series` in `settle`.
    #[serde(skip)]
    place: String,
}

/// A meeting with fewer words than this isn't summarised by itself.
const FEW_WORDS: usize = 20;

fn default_title(created: &DateTime<Local>) -> String {
    format!("{} {}", t("Meeting", "פגישה"), date_time(created))
}

impl Meeting {
    pub fn new() -> Self {
        let created = Local::now();
        Self {
            id: created.format("%Y-%m-%d_%H-%M-%S").to_string(),
            title: default_title(&created),
            created,
            call_app: None,
            call_title: None,
            duration_secs: 0,
            notes: String::new(),
            transcript: Vec::new(),
            enhanced: None,
            summary_due: false,
            qa: Vec::new(),
            series: None,
            drive: false,
            drive_hash: None,
            drive_link: None,
            drop_audio: true,
            transcribed: false,
            place: String::new(),
        }
    }

    /// Notes which online meeting this is, and names it after the meeting unless the person
    /// already renamed it.
    pub fn set_call(&mut self, app: &str, title: Option<&str>) {
        let when = date_time(&self.created);
        let auto = |app: Option<&str>, title: Option<&str>| {
            let app = app.unwrap_or(t("Meeting", "פגישה"));
            match title {
                // Google Meet's code for a call without a name says nothing by itself.
                Some(code) if is_code(code) => format!("{app} {code}"),
                Some(title) => title.to_string(),
                None => format!("{app} {when}"),
            }
        };
        if self.title == auto(self.call_app.as_deref(), self.call_title.as_deref()) {
            self.title = auto(Some(app), title);
        }
        self.call_app = Some(app.into());
        self.call_title = title.map(String::from);
    }

    /// Whether enough was said or written for a summary nobody asked for. From a few stray
    /// words, the AI would make things up.
    pub fn worth_summary(&self) -> bool {
        let words = self.transcript.iter().flat_map(|s| s.text.split_whitespace());
        !self.notes.trim().is_empty() || words.take(FEW_WORDS).count() == FEW_WORDS
    }

    pub fn dir(&self, root: &Path) -> PathBuf {
        root.join(&self.place).join(&self.id)
    }

    /// Moves the meeting's folder to where its series belongs. Must not be called while the
    /// meeting is being recorded, because its audio files are open.
    pub fn settle(&mut self, root: &Path) -> anyhow::Result<()> {
        let place = self.series.as_deref().map(folder_name).unwrap_or_default();
        if place == self.place {
            return Ok(());
        }
        let from = self.dir(root);
        let to = root.join(&place).join(&self.id);
        if from.exists() {
            anyhow::ensure!(!to.exists(), "{} already exists", to.display());
            std::fs::create_dir_all(root.join(&place))?;
            std::fs::rename(&from, &to)?;
            if !self.place.is_empty() {
                // Only succeeds when the old series folder is now empty.
                let _ = std::fs::remove_dir(root.join(&self.place));
            }
        }
        self.place = place;
        Ok(())
    }

    /// Adds a segment, keeping the transcript in time order.
    pub fn add_segment(&mut self, segment: Segment) {
        let at = self
            .transcript
            .partition_point(|s| s.start_ms <= segment.start_ms);
        self.transcript.insert(at, segment);
    }

    /// Puts right a word that was heard wrong, in the transcript and the summary. Returns in how
    /// many places.
    pub fn correct(&mut self, entry: &Entry) -> usize {
        let texts = self.transcript.iter_mut().map(|s| &mut s.text);
        let mut places = 0;
        for text in texts.chain(&mut self.enhanced) {
            let (right, n) = dictionary::correct(text, std::slice::from_ref(entry));
            *text = right;
            places += n;
        }
        places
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
        let mut meeting: Self = serde_json::from_str(&text)?;
        // Before 0.3, a summary that failed was saved as an empty one.
        meeting.enhanced = meeting.enhanced.filter(|e| !e.trim().is_empty());
        Ok(meeting)
    }
}

fn subfolders(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect()
}

/// Lists saved meetings, newest first, including those inside series folders.
pub fn list(root: &Path) -> Vec<Meeting> {
    let mut out = Vec::new();
    for name in subfolders(root) {
        if root.join(&name).join("meeting.json").exists() {
            out.extend(Meeting::load(root, &name));
            continue;
        }
        let folder = root.join(&name);
        for id in subfolders(&folder) {
            if let Ok(mut m) = Meeting::load(&folder, &id) {
                m.place = name.clone();
                // The folder wins: people may rename it or move meetings between folders.
                if m.series.as_deref().map(folder_name).as_ref() != Some(&name) {
                    m.series = Some(name.clone());
                }
                out.push(m);
            }
        }
    }
    out.sort_by_key(|m| std::cmp::Reverse(m.created));
    out
}

/// A series name as a folder name that Windows, macOS and Linux all accept.
pub fn folder_name(series: &str) -> String {
    let clean: String = series
        .chars()
        .map(|c| {
            if c.is_control() || r#"/\:*?"<>|"#.contains(c) {
                '-'
            } else {
                c
            }
        })
        .take(60)
        .collect();
    let clean = clean.trim_matches(|c: char| c == '.' || c.is_whitespace());
    let stem = clean.split('.').next().unwrap_or("").trim().to_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.ends_with(|c: char| c.is_ascii_digit()));
    if clean.is_empty() || reserved {
        format!("_{clean}")
    } else {
        clean.to_string()
    }
}

/// Names of all recurring meetings, in alphabetical order.
pub fn series_names(meetings: &[Meeting]) -> Vec<String> {
    let mut names: Vec<String> = meetings.iter().filter_map(|m| m.series.clone()).collect();
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup();
    names
}

/// The series a meeting probably belongs to: one with its name, or one that already has a
/// meeting with the same title.
pub fn guess_series(meetings: &[Meeting], m: &Meeting) -> Option<String> {
    let title = m.title.trim().to_lowercase();
    if m.series.is_some() || title.is_empty() || m.title == default_title(&m.created) {
        return None;
    }
    meetings
        .iter()
        .filter(|other| other.id != m.id)
        .find(|other| {
            other.title.trim().to_lowercase() == title
                || other
                    .series
                    .as_ref()
                    .is_some_and(|s| s.to_lowercase() == title)
        })
        .and_then(|other| other.series.clone())
}

fn csv_row(out: &mut String, cells: &[&str]) {
    for (i, cell) in cells.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push('"');
        // Spreadsheets run cells that start like this as formulas.
        if cell.starts_with(['=', '+', '-', '@', '\t', '\r']) {
            out.push('\'');
        }
        out.push_str(&cell.replace('"', "\"\""));
        out.push('"');
    }
    out.push_str("\r\n");
}

/// Two spreadsheets (CSV): one row per meeting, and one row per thing said.
pub fn to_csv(meetings: &[&Meeting]) -> (String, String) {
    // The byte order mark makes Excel read Hebrew and other scripts correctly.
    let mut list = String::from("\u{feff}");
    let mut lines = String::from("\u{feff}");
    csv_row(
        &mut list,
        &[
            "date", "time", "series", "meeting", "minutes", "my notes", "AI notes",
        ],
    );
    csv_row(
        &mut lines,
        &["date", "time", "series", "meeting", "at", "speaker", "text"],
    );
    for m in meetings {
        let date = m.created.format("%Y-%m-%d").to_string();
        let time = m.created.format("%H:%M").to_string();
        let series = m.series.as_deref().unwrap_or("");
        csv_row(
            &mut list,
            &[
                &date,
                &time,
                series,
                &m.title,
                &m.duration_secs.div_ceil(60).to_string(),
                m.notes.trim(),
                m.enhanced.as_deref().unwrap_or("").trim(),
            ],
        );
        for s in clean_transcript(&m.transcript) {
            csv_row(
                &mut lines,
                &[
                    &date,
                    &time,
                    series,
                    &m.title,
                    &fmt_ms(s.start_ms),
                    s.speaker.label(),
                    s.text.trim(),
                ],
            );
        }
    }
    (list, lines)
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

    #[test]
    fn stray_words_are_not_summarised() {
        let mut m = Meeting::new();
        assert!(!m.worth_summary());
        m.add_segment(Segment {
            start_ms: 0,
            end_ms: 1000,
            speaker: Speaker::Me,
            text: "Thank you.".into(),
        });
        assert!(!m.worth_summary());
        m.notes = "Budget: 10,000".into();
        assert!(m.worth_summary());
        m.notes.clear();
        m.transcript[0].text = "word ".repeat(FEW_WORDS);
        assert!(m.worth_summary());
    }

    fn seg(start: u64, speaker: Speaker, text: &str) -> Segment {
        Segment {
            start_ms: start,
            end_ms: start + 3000,
            speaker,
            text: text.into(),
        }
    }

    #[test]
    fn a_word_is_put_right_in_the_transcript_and_summary() {
        let mut m = Meeting::new();
        m.add_segment(seg(0, Speaker::Them, "Cooper Netties is up, cooper netties is fast"));
        m.enhanced = Some("- Move to **Cooper Netties**".into());
        let entry = Entry::new("Kubernetes", "cooper netties").unwrap();
        assert_eq!(m.correct(&entry), 3);
        assert_eq!(m.transcript[0].text, "Kubernetes is up, Kubernetes is fast");
        assert_eq!(m.enhanced.as_deref(), Some("- Move to **Kubernetes**"));
        assert_eq!(m.correct(&entry), 0);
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
        m.set_call("Google Meet", Some("abc-defg-hij"));
        assert_eq!(m.title, "Google Meet abc-defg-hij");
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

    fn temp(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("hed-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        root
    }

    #[test]
    fn a_series_meeting_moves_to_its_folder_and_back() {
        let root = temp("series");
        let mut m = Meeting::new();
        m.save(&root).unwrap();
        std::fs::write(m.dir(&root).join("mic.wav"), "audio").unwrap();
        m.series = Some("סטטוס שבועי: צוות".into());
        m.settle(&root).unwrap();
        m.save(&root).unwrap();
        let folder = root.join("סטטוס שבועי- צוות");
        assert!(folder.join(&m.id).join("mic.wav").exists());
        assert!(!root.join(&m.id).exists());

        let mut listed = list(&root);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].series, m.series);
        assert_eq!(listed[0].dir(&root), m.dir(&root));

        // Renaming the folder outside Hed renames the series.
        std::fs::rename(&folder, root.join("Team")).unwrap();
        listed = list(&root);
        assert_eq!(listed[0].series.as_deref(), Some("Team"));

        listed[0].series = None;
        listed[0].settle(&root).unwrap();
        assert!(root.join(&m.id).join("mic.wav").exists());
        assert!(!root.join("Team").exists());
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn series_folders_stay_inside_the_data_folder() {
        for name in [
            "../../etc",
            "..",
            "/abs",
            "C:\\x",
            "  ",
            "con",
            "NUL.txt",
            "LPT1",
        ] {
            let folder = folder_name(name);
            assert!(!folder.is_empty() && folder != "..", "{name}");
            assert!(!folder.contains(['/', '\\', ':']), "{name} -> {folder}");
            assert_ne!(folder.to_lowercase(), "con");
        }
        assert_eq!(folder_name("NUL.txt"), "_NUL.txt");
        assert_eq!(folder_name("Weekly sync"), "Weekly sync");
    }

    #[test]
    fn a_repeated_title_suggests_the_same_series() {
        let mut old = Meeting::new();
        old.id = "old".into();
        old.title = "Design review".into();
        old.series = Some("Design".into());
        let mut new = Meeting::new();
        assert_eq!(guess_series(&[old.clone()], &new), None);
        new.title = "design review ".into();
        assert_eq!(guess_series(&[old.clone()], &new), Some("Design".into()));
        new.title = "Design".into();
        assert_eq!(guess_series(&[old], &new), Some("Design".into()));
    }

    #[test]
    fn csv_quotes_text_and_disarms_formulas() {
        let mut m = Meeting::new();
        m.title = "Q1, \"final\"".into();
        m.add_segment(seg(61_000, Speaker::Them, "=HYPERLINK(1)"));
        let (list, lines) = to_csv(&[&m]);
        assert!(list.starts_with('\u{feff}'));
        assert!(list.contains("\"Q1, \"\"final\"\"\""));
        assert!(lines.contains("\"01:01\",\"Them\",\"'=HYPERLINK(1)\""));
        assert_eq!(lines.lines().count(), 2);
    }
}
