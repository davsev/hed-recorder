//! Which calls are recorded without asking: those whose title or participants match a text
//! the person entered.

use super::Call;

/// Whether one of `rules` is in the call's title, or in a participant's name or address.
pub fn wanted(rules: &[String], call: &Call) -> bool {
    let texts: Vec<String> = call
        .title
        .iter()
        .chain(&call.people)
        .map(|t| plain(t))
        .collect();
    rules
        .iter()
        .map(|r| plain(r))
        .any(|rule| texts.iter().any(|text| has_words(text, &rule)))
}

/// Lower case, with single spaces.
pub(super) fn plain(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    words.join(" ").to_lowercase()
}

/// Whole words only: "Ann" must not record a call named "Planning".
fn has_words(text: &str, words: &str) -> bool {
    let (Some(first), Some(last)) = (words.chars().next(), words.chars().next_back()) else {
        return false;
    };
    text.match_indices(words).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + words.len()..].chars().next();
        let joined =
            |a: Option<char>, b: char| a.is_some_and(char::is_alphanumeric) && b.is_alphanumeric();
        !joined(before, first) && !joined(after, last)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_and_people_match_by_whole_words() {
        let call = Call {
            app: "Google Meet".into(),
            title: Some("פגישת צוות  שבועית / Planning".into()),
            people: vec!["Dana Levi".into(), "dana@acme.com".into()],
            certain: true,
            source: "Google Chrome",
        };
        let wanted = |rule: &str| wanted(&[rule.to_string()], &call);
        for rule in [
            "planning",
            "צוות שבועית",
            " DANA ",
            "dana levi",
            "dana@acme.com",
            "@acme.com",
            "acme.com",
        ] {
            assert!(wanted(rule), "{rule}");
        }
        for rule in ["", "  ", "Ann", "plan", "ana", "acme.co", "Google Meet"] {
            assert!(!wanted(rule), "{rule}");
        }
    }
}
