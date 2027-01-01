//! Names and terms the person taught Hed. They are hinted to the speech model, corrected in
//! what it writes, and passed on to the AI that writes the summary.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// How it's written.
    pub term: String,
    /// What the speech model writes instead, when that is known. Always corrected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub heard: Option<String>,
}

impl Entry {
    /// `None` when there is no term.
    pub fn new(term: &str, heard: &str) -> Option<Self> {
        let (term, heard) = (clean(term), clean(heard));
        if !term.chars().any(char::is_alphanumeric) {
            return None;
        }
        let heard = (heard != term && heard.chars().any(char::is_alphanumeric)).then_some(heard);
        Some(Self { term, heard })
    }
}

/// One line, single spaces, without invisible characters.
fn clean(text: &str) -> String {
    let visible: String = text
        .chars()
        .filter(|c| !is_direction_mark(*c) && *c != '\u{feff}')
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    visible.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_direction_mark(c: char) -> bool {
    matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

/// For comparing: lower case, and Hebrew's own quote marks as the keyboard's.
fn fold(c: char) -> char {
    match c {
        '׳' | '’' | '‘' => '\'',
        '״' | '”' | '“' => '"',
        _ => c.to_lowercase().next().unwrap_or(c),
    }
}

fn folded(text: &str) -> Vec<char> {
    text.chars().map(fold).collect()
}

fn is_hebrew(c: char) -> bool {
    ('א'..='ת').contains(&c)
}

/// Adds `new`, the last ones being the newest. A mishearing has one correction: the latest.
/// Returns whether the dictionary changed.
pub fn add(entries: &mut Vec<Entry>, new: Entry) -> bool {
    if entries.contains(&new) {
        return false;
    }
    let key = new.heard.as_deref().map(folded);
    let term = folded(&new.term);
    entries.retain(|e| match &key {
        Some(_) => e.heard.as_deref().map(folded) != key,
        None => e.heard.is_some() || folded(&e.term) != term,
    });
    entries.push(new);
    true
}

/// Reads a list: a term on each line, or `misspelling,correction`.
pub fn parse(bytes: &[u8]) -> Vec<Entry> {
    let text = decode(bytes);
    let separator = separator(&text);
    rows(&text, separator)
        .into_iter()
        .filter_map(|row| {
            let mut cells = row.iter().map(|c| c.trim()).filter(|c| !c.is_empty());
            let first = cells.next()?;
            let second = cells.next();
            if second.is_some_and(|s| is_header(first, s)) {
                return None;
            }
            match second {
                Some(correction) => Entry::new(correction, first),
                None => Entry::new(first, ""),
            }
        })
        .collect()
}

fn is_header(first: &str, second: &str) -> bool {
    first.eq_ignore_ascii_case("misspelling") && second.eq_ignore_ascii_case("correction")
}

/// Excel writes UTF-8, UTF-16, or on a Hebrew Windows the older Windows-1255.
fn decode(bytes: &[u8]) -> String {
    let wide = |unit: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = bytes[2..].as_chunks::<2>().0.iter().map(|b| unit(*b)).collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xFF, 0xFE, ..] => wide(u16::from_le_bytes),
        [0xFE, 0xFF, ..] => wide(u16::from_be_bytes),
        _ => String::from_utf8(bytes.to_vec()).unwrap_or_else(|_| {
            bytes
                .iter()
                .map(|&b| match b {
                    0xE0..=0xFA => char::from_u32('א' as u32 + u32::from(b - 0xE0)).unwrap_or('?'),
                    0x91 | 0x92 | 0xD7 => '\'',
                    0x93 | 0x94 | 0xD8 => '"',
                    0x96 | 0x97 => '-',
                    0xFD | 0xFE => '\u{200e}',
                    _ => b as char,
                })
                .collect()
        }),
    }
}

/// Some countries' Excel separates with semicolons, and its Unicode text with tabs.
fn separator(text: &str) -> char {
    [',', '\t', ';']
        .into_iter()
        .max_by_key(|c| (text.lines().filter(|l| l.contains(*c)).count(), *c == ','))
        .unwrap_or(',')
}

fn rows(text: &str, separator: char) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    for line in text.lines() {
        let mut cells = vec![String::new()];
        let mut quoted = false;
        let mut chars = line.trim_start_matches('\u{feff}').chars().peekable();
        while let Some(c) = chars.next() {
            let cell = cells.last_mut().expect("starts with one");
            match c {
                '"' if quoted && chars.peek() == Some(&'"') => {
                    chars.next();
                    cell.push('"');
                }
                '"' if quoted => quoted = false,
                // Inside a word it's Hebrew's mark for initials, as in צה"ל.
                '"' if cell.trim().is_empty() => quoted = true,
                _ if c == separator && !quoted => cells.push(String::new()),
                _ => cell.push(c),
            }
        }
        rows.push(cells);
    }
    rows
}

/// Mishearings this short are only corrected as whole words, never after a Hebrew prefix.
const SHORT: usize = 4;

/// Replaces every known mishearing in `text`. Returns the text and how many were replaced.
pub fn correct(text: &str, entries: &[Entry]) -> (String, usize) {
    let mut wrong: Vec<(Vec<char>, &str)> = entries
        .iter()
        .filter_map(|e| Some((folded(e.heard.as_deref()?), e.term.as_str())))
        .collect();
    if wrong.is_empty() {
        return (text.to_string(), 0);
    }
    // "Cooper Netties" before "Cooper".
    wrong.sort_by_key(|(heard, _)| std::cmp::Reverse(heard.len()));
    let chars: Vec<char> = text.chars().collect();
    let plain: Vec<char> = chars.iter().copied().map(fold).collect();
    let mut out = String::with_capacity(text.len());
    let (mut i, mut count) = (0, 0);
    while i < chars.len() {
        let found = starts_word(&plain, i)
            .then(|| wrong.iter().find_map(|(h, term)| Some((match_at(&plain, i, h)?, h, term))))
            .flatten();
        let Some((prefix, heard, term)) = found else {
            out.push(chars[i]);
            i += 1;
            continue;
        };
        out.extend(&chars[i..i + prefix]);
        // ב-Kubernetes, but בנועה.
        if prefix > 0 && !term.starts_with(is_hebrew) {
            out.push('-');
        }
        out.push_str(term);
        i += prefix + heard.len();
        count += 1;
    }
    (out, count)
}

/// Whether `heard` is the word or words at `i`, and after how many letters of a Hebrew prefix
/// such as "וב".
fn match_at(text: &[char], i: usize, heard: &[char]) -> Option<usize> {
    let most = if heard.len() >= SHORT && is_hebrew(heard[0]) { 3 } else { 0 };
    let letters = text[i..].iter().take(most).take_while(|c| "והבלמשכ".contains(**c)).count();
    (0..=letters).find(|n| {
        text[i + n..].starts_with(heard) && ends_word(text, i + n + heard.len())
    })
}

fn joins(text: &[char], quote: usize) -> bool {
    // Hebrew initials and sounds: צה"ל, צ'יפס.
    matches!(text.get(quote), Some('"' | '\''))
        && text.get(quote + 1).copied().is_some_and(is_hebrew)
        && quote > 0
        && is_hebrew(text[quote - 1])
}

fn starts_word(text: &[char], i: usize) -> bool {
    i == 0 || !(text[i - 1].is_alphanumeric() || joins(text, i - 1))
}

fn ends_word(text: &[char], end: usize) -> bool {
    !(text.get(end).is_some_and(|c| c.is_alphanumeric()) || joins(text, end))
}

/// Corrections written in a meeting's notes: "they said Hed, not head" or "הם אמרו נועה, לא
/// נוהה". Only with "said", because "Thursday, not Wednesday" is a decision.
/// Returns the other notes, and the corrections.
pub fn from_notes(notes: &str) -> (String, Vec<Entry>) {
    let mut found = Vec::new();
    let rest: Vec<&str> = notes
        .lines()
        .filter(|line| correction(line).map(|entry| found.push(entry)).is_none())
        .collect();
    (rest.join("\n"), found)
}

fn correction(line: &str) -> Option<Entry> {
    const SAID: [&str; 7] = ["said", "אמרו", "אמר", "אמרה", "אמרתי", "אמרנו", "נאמר"];
    const NOT: [&str; 3] = ["not", "לא", "ולא"];
    let line = clean(line);
    let words: Vec<&str> = line.split(' ').collect();
    let is = |word: &str, any: &[&str]| any.contains(&word.to_lowercase().as_str());
    // At most "- I think they" before it.
    let said = words.iter().take(4).position(|w| is(w, &SAID))?;
    // The comma tells it from "they said they will not come".
    let not = (said + 2..words.len()).find(|&i| is(words[i], &NOT) && words[i - 1].ends_with(','))?;
    let bare = |words: &[&str]| {
        words
            .join(" ")
            .trim_matches(|c: char| c.is_whitespace() || ",.;:\"“”".contains(c))
            .to_string()
    };
    let (right, wrong) = (bare(&words[said + 1..not]), bare(&words[not + 1..]));
    // Longer than a name is a sentence about something else.
    let short = |text: &str| (1..=5).contains(&text.split_whitespace().count());
    if !short(&right) || !short(&wrong) {
        return None;
    }
    Entry::new(&right, &wrong).filter(|e| e.heard.is_some())
}

/// Each term once, the newest first.
fn terms(entries: &[Entry]) -> Vec<&str> {
    let mut seen = std::collections::HashSet::new();
    entries
        .iter()
        .rev()
        .map(|e| e.term.as_str())
        .filter(|t| seen.insert(folded(t)))
        .collect()
}

/// The terms as text that came before, which makes the speech model likelier to write them.
/// As many of the newest as fit in `max` tokens.
pub fn hint(entries: &[Entry], max: usize, tokens: impl Fn(&str) -> usize) -> Option<String> {
    let mut left = max;
    let mut fit: Vec<&str> = terms(entries)
        .into_iter()
        .take_while(|term| {
            let cost = tokens(&format!(" {term},"));
            let fits = cost <= left;
            left = left.saturating_sub(cost);
            fits
        })
        .collect();
    // The model minds the end most.
    fit.reverse();
    (!fit.is_empty()).then(|| format!("{}.", fit.join(", ")))
}

/// How much of the dictionary the AI gets, in characters.
const FOR_AI: usize = 4000;

/// What the AI is told about the dictionary; empty without one.
pub fn for_ai(entries: &[Entry]) -> String {
    let mut out = String::new();
    let mut left = FOR_AI;
    for term in terms(entries) {
        let size = term.chars().count() + 2;
        if size > left {
            break;
        }
        left -= size;
        if !out.is_empty() {
            out.push_str(", ");
        }
        out.push_str(term);
    }
    if out.is_empty() {
        return out;
    }
    format!(
        "Names and terms this person uses, spelled right. Speech recognition may have written \
one of them as similar-sounding words; where that is clearly what happened, write it as here. \
Don't mention one that wasn't said: {out}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pair(heard: &str, term: &str) -> Entry {
        Entry::new(term, heard).unwrap()
    }

    fn word(term: &str) -> Entry {
        Entry::new(term, "").unwrap()
    }

    #[test]
    fn a_list_has_terms_and_corrections() {
        let csv = "\u{feff}misspelling,correction\r\nKubernetes\r\n\r\nwhisper flow,Wispr Flow\r\n\"Acme, Inc.\"\r\nצה\"ל\r\n,,\r\n";
        assert_eq!(
            parse(csv.as_bytes()),
            [
                word("Kubernetes"),
                pair("whisper flow", "Wispr Flow"),
                word("Acme, Inc."),
                word("צה\"ל"),
            ]
        );
    }

    #[test]
    fn lists_saved_by_excel_are_read() {
        let want = [pair("נועה", "נעה")];
        // Windows-1255, as a Hebrew Excel saves CSV.
        assert_eq!(parse(b"\xF0\xE5\xF2\xE4,\xF0\xF2\xE4\r\n"), want);
        let mut wide = vec![0xFF, 0xFE];
        wide.extend("נועה\tנעה\r\n".encode_utf16().flat_map(u16::to_le_bytes));
        assert_eq!(parse(&wide), want);
        assert_eq!(parse("נועה;נעה\n".as_bytes()), want);
    }

    #[test]
    fn whole_words_are_corrected_in_any_case() {
        let list = [pair("head", "Hed"), pair("cooper", "Cooper"), pair("cooper netties", "Kubernetes")];
        let fix = |t: &str| correct(t, &list).0;
        assert_eq!(fix("Head's on Cooper Netties."), "Hed's on Kubernetes.");
        assert_eq!(fix("ahead, heading"), "ahead, heading");
        assert_eq!(correct("head head", &list), ("Hed Hed".into(), 2));
        // What was put in isn't corrected again.
        let circle = [pair("a", "b"), pair("b", "a")];
        assert_eq!(correct("a b", &circle).0, "b a");
    }

    #[test]
    fn hebrew_prefixes_stay() {
        let list = [pair("קוברנטיס", "Kubernetes"), pair("נוהה", "נועה"), pair("גירה", "ג'ירה"), pair("צה", "X")];
        let fix = |t: &str| correct(t, &list).0;
        assert_eq!(fix("עברנו לקוברנטיס, ושבקוברנטיס"), "עברנו ל-Kubernetes, ושב-Kubernetes");
        assert_eq!(fix("ב-קוברנטיס"), "ב-Kubernetes");
        assert_eq!(fix("דיברתי ונוהה ענתה"), "דיברתי ונועה ענתה");
        // Another word that only ends the same, and initials.
        assert_eq!(fix("סגירה"), "סגירה");
        assert_eq!(fix("צה\"ל צה״ל"), "צה\"ל צה״ל");
        assert_eq!(correct("ג׳ירה", &[pair("ג'ירה", "Jira")]).0, "Jira");
    }

    #[test]
    fn notes_say_what_was_heard_wrong() {
        let notes = "- they said Wispr Flow, not \"whisper flow\".\nהם אמרו Datadog, לא דטה דוג\n\
Thursday, not Wednesday\nThey said they will not come\nsaid\nshe said no";
        let (rest, found) = from_notes(notes);
        assert_eq!(found, [pair("whisper flow", "Wispr Flow"), pair("דטה דוג", "Datadog")]);
        assert_eq!(
            rest,
            "Thursday, not Wednesday\nThey said they will not come\nsaid\nshe said no"
        );
    }

    #[test]
    fn the_latest_correction_wins() {
        let mut list = vec![word("Hed"), pair("head", "Hedd")];
        assert!(!add(&mut list, word("Hed")));
        assert!(add(&mut list, pair("Head", "Hed")));
        assert!(add(&mut list, word("HED")));
        assert_eq!(list, [pair("Head", "Hed"), word("HED")]);
        assert_eq!(Entry::new(" \u{200f} ", "x"), None);
        assert_eq!(Entry::new("a\0b", "").unwrap().term, "a b");
    }

    #[test]
    fn the_newest_terms_are_hinted_as_far_as_they_fit() {
        let list = [word("one"), word("two"), pair("free", "three"), pair("tree", "three")];
        let each = |_: &str| 1;
        assert_eq!(hint(&list, 2, each).unwrap(), "two, three.");
        assert_eq!(hint(&list, 9, each).unwrap(), "one, two, three.");
        assert_eq!(hint(&[], 9, each), None);
        assert!(for_ai(&[]).is_empty());
        assert!(for_ai(&list).ends_with("three, two, one"));
    }
}
