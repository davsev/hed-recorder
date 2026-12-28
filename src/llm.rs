//! Notes and answers from a language model: a local Ollama by default, or any
//! OpenAI-compatible server.

use std::time::Duration;

use anyhow::{Context as _, anyhow};
use serde_json::{Value, json};

use crate::settings::Settings;
use crate::store::Meeting;

#[derive(Clone, Debug)]
pub struct LlmConfig {
    pub base_url: String,
    pub model: String,
    pub api_key: String,
}

impl From<&Settings> for LlmConfig {
    fn from(s: &Settings) -> Self {
        Self {
            base_url: s.llm_base_url.trim().trim_end_matches('/').to_string(),
            model: s.llm_model.trim().to_string(),
            api_key: s.llm_api_key.trim().to_string(),
        }
    }
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(600)))
        .http_status_as_error(false)
        .build()
        .into()
}

fn is_ollama(base: &str) -> bool {
    base.contains(":11434")
}

/// Sends one system and one user message and returns the reply.
pub fn chat(cfg: &LlmConfig, system: &str, user: &str) -> anyhow::Result<String> {
    anyhow::ensure!(
        !cfg.base_url.is_empty(),
        "Set the AI server address in Settings"
    );
    anyhow::ensure!(!cfg.model.is_empty(), "Set the AI model name in Settings");
    let messages = json!([
        {"role": "system", "content": system},
        {"role": "user", "content": user},
    ]);
    let agent = agent();
    let (url, body) = if is_ollama(&cfg.base_url) {
        // Ollama's own API lets us ask for a context long enough for an hour of transcript.
        let root = cfg.base_url.trim_end_matches("/v1");
        (
            format!("{root}/api/chat"),
            json!({"model": cfg.model, "messages": messages, "stream": false,
                   "options": {"num_ctx": 32768, "temperature": 0.3}}),
        )
    } else {
        (
            format!("{}/chat/completions", cfg.base_url),
            json!({"model": cfg.model, "messages": messages, "temperature": 0.3}),
        )
    };
    let mut req = agent.post(&url).header("Content-Type", "application/json");
    if !cfg.api_key.is_empty() {
        req = req.header("Authorization", &format!("Bearer {}", cfg.api_key));
    }
    let mut resp = req.send_json(&body).map_err(|e| {
        if is_ollama(&cfg.base_url) {
            anyhow!(crate::tr!(
                "Can't reach Ollama at {} ({e}). Install it from ollama.com and run `ollama pull {}`",
                "אין תשובה מ-Ollama בכתובת {} ({e}). מתקינים אותו מהאתר ollama.com ומריצים \u{2066}`ollama pull {}`\u{2069}",
                cfg.base_url,
                cfg.model
            ))
        } else {
            anyhow!(crate::tr!("Can't reach the AI server at {} ({e})", "אין תשובה משרת ה-AI בכתובת {} ({e})", cfg.base_url))
        }
    })?;
    let status = resp.status();
    let text = resp
        .body_mut()
        .read_to_string()
        .context("reading the AI server's reply")?;
    if !status.is_success() {
        let detail: String = serde_json::from_str::<Value>(&text)
            .ok()
            .and_then(|v| {
                v.pointer("/error/message")
                    .or_else(|| v.get("error"))
                    .and_then(|e| e.as_str().map(str::to_string))
            })
            .unwrap_or_else(|| text.chars().take(300).collect());
        return Err(anyhow!(crate::tr!("The AI server said {status}: {detail}", "שרת ה-AI ענה {status}: {detail}")));
    }
    let v: Value = serde_json::from_str(&text).context("the AI server's reply isn't JSON")?;
    let content = v
        .pointer("/message/content")
        .or_else(|| v.pointer("/choices/0/message/content"))
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!(crate::lang::t("The AI server's reply has no text", "אין טקסט בתשובה של שרת ה-AI")))?;
    Ok(strip_thinking(content).trim().to_string())
}

/// Some models write their reasoning in `<think>` tags before the answer.
pub fn strip_thinking(text: &str) -> String {
    let mut out = text.to_string();
    while let Some(start) = out.find("<think>") {
        match out[start..].find("</think>") {
            Some(end) => out.replace_range(start..start + end + "</think>".len(), ""),
            None => {
                out.truncate(start);
                break;
            }
        }
    }
    out
}

/// Keeps the start and end of very long transcripts so they fit the model.
fn fit(text: &str, max_chars: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max_chars {
        return text.to_string();
    }
    let half = max_chars / 2;
    let head: String = chars[..half].iter().collect();
    let tail: String = chars[chars.len() - half..].iter().collect();
    format!("{head}\n[… middle of the meeting left out for length …]\n{tail}")
}

const NOTES_SYSTEM: &str = "You turn meeting transcripts into clear, faithful notes. \
Write in the same language the meeting was held in. Use only what the transcript and the \
person's own notes say; never invent names, numbers or commitments. The person's own notes \
show what mattered to them: keep every point they wrote and expand it with detail from the \
transcript. \"Me\" in the transcript is the person; \"Them\" is everyone else on the call.\n\n\
Answer in Markdown with these sections, leaving out any that would be empty:\n\
## Summary (2-4 sentences)\n## Key points (bullets, grouped by topic with ### headings when \
there are several topics)\n## Decisions\n## Action items (- [ ] owner: task, due date if said)\n\
## Open questions\n\nStart directly with the first heading.";

pub fn enhance(cfg: &LlmConfig, meeting: &Meeting) -> anyhow::Result<String> {
    let transcript = meeting.transcript_text();
    anyhow::ensure!(
        !transcript.trim().is_empty() || !meeting.notes.trim().is_empty(),
        "There's nothing to write notes from yet: no transcript and no notes"
    );
    let user = format!(
        "Meeting: {}\nDate: {}\n\nMy notes:\n{}\n\nTranscript:\n{}",
        meeting.title,
        meeting.created.format("%Y-%m-%d %H:%M"),
        if meeting.notes.trim().is_empty() {
            "(none)"
        } else {
            meeting.notes.trim()
        },
        fit(&transcript, 100_000),
    );
    chat(cfg, NOTES_SYSTEM, &user)
}

pub fn answer(cfg: &LlmConfig, meeting: &Meeting, question: &str) -> anyhow::Result<String> {
    let system = "You answer questions about one meeting, using only its transcript and notes. \
If they don't say, answer that the meeting didn't cover it. Be brief. Answer in the language \
of the question.";
    let user = format!(
        "Meeting: {}\n\nNotes:\n{}\n\n{}\n\nTranscript:\n{}\n\nQuestion: {question}",
        meeting.title,
        meeting.notes,
        meeting.enhanced.as_deref().unwrap_or(""),
        fit(&meeting.transcript_text(), 100_000),
    );
    chat(cfg, system, &user)
}

/// Tidies dictated text: punctuation, filler words, false starts. Same language, same meaning.
pub fn clean_dictation(cfg: &LlmConfig, text: &str) -> anyhow::Result<String> {
    let system = "Clean up dictated text. Fix punctuation and capitalisation, remove filler \
words (um, uh, like, you know) and false starts, and apply spoken corrections (\"no wait, I \
mean…\"). Keep the language, wording and meaning; don't answer it or add anything. Reply with \
the cleaned text only.";
    chat(cfg, system, text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reasoning_tags_are_removed() {
        assert_eq!(
            strip_thinking("<think>hmm</think>\n## Summary"),
            "\n## Summary"
        );
        assert_eq!(strip_thinking("ok <think>never closed"), "ok ");
    }

    #[test]
    fn long_text_keeps_both_ends() {
        let text = format!("START{}END", "x".repeat(1000));
        let out = fit(&text, 100);
        assert!(out.starts_with("START") && out.ends_with("END"));
        assert!(out.len() < 200);
    }
}
