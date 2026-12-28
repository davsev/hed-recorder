//! Copies of meetings in the person's own Google Drive.
//!
//! Hed talks to Google directly; there is no server in between. It asks only for the
//! `drive.file` scope, so it can see the files it made and nothing else in the Drive.
//! Audio is never uploaded: only the notes and the transcript, as a Google Doc.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use anyhow::{Context as _, anyhow, bail, ensure};
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::bus::{AppEvent, Bus};
use crate::settings::{Settings, config_dir};
use crate::store::Meeting;

const SCOPE: &str = "https://www.googleapis.com/auth/drive.file";
const FOLDER: &str = "application/vnd.google-apps.folder";
const DOC: &str = "application/vnd.google-apps.document";
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(300);

/// Identifies Hed to Google. Google calls desktop apps "public clients": the secret in a
/// downloaded app can't be kept secret, and sign-in is protected by PKCE instead.
#[derive(Clone, Debug, PartialEq)]
pub struct Client {
    pub id: String,
    pub secret: String,
}

/// The client from Settings, or the one given when Hed was built.
pub fn client(settings: &Settings) -> Option<Client> {
    let own = Client {
        id: settings.google_client_id.trim().into(),
        secret: settings.google_client_secret.trim().into(),
    };
    let built_in = Client {
        id: option_env!("HED_GOOGLE_CLIENT_ID")
            .unwrap_or("")
            .trim()
            .into(),
        secret: option_env!("HED_GOOGLE_CLIENT_SECRET")
            .unwrap_or("")
            .trim()
            .into(),
    };
    [own, built_in].into_iter().find(|c| !c.id.is_empty())
}

/// The connected Google account, kept in its own file that only this user can read.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Account {
    pub email: String,
    refresh_token: String,
    client_id: String,
    client_secret: String,
}

impl Account {
    fn path() -> PathBuf {
        config_dir().join("google.json")
    }

    pub fn load() -> Option<Self> {
        serde_json::from_str(&std::fs::read_to_string(Self::path()).ok()?).ok()
    }

    fn save(&self) -> anyhow::Result<()> {
        let path = Self::path();
        std::fs::create_dir_all(config_dir())?;
        // Start from a new file, so that it never has wider permissions.
        let _ = std::fs::remove_file(&path);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o600);
        }
        options
            .open(&path)?
            .write_all(serde_json::to_string_pretty(self)?.as_bytes())?;
        Ok(())
    }

    /// Forgets the account here first, then asks Google to cancel the access.
    pub fn sign_out(self) {
        let _ = std::fs::remove_file(Self::path());
        std::thread::spawn(move || {
            let _ = agent()
                .post(&Endpoints::default().revoke)
                .send_form([("token", self.refresh_token.as_str())]);
        });
    }
}

#[derive(Clone)]
struct Endpoints {
    auth: String,
    token: String,
    revoke: String,
    drive: String,
    upload: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            auth: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token: "https://oauth2.googleapis.com/token".into(),
            revoke: "https://oauth2.googleapis.com/revoke".into(),
            drive: "https://www.googleapis.com/drive/v3".into(),
            upload: "https://www.googleapis.com/upload/drive/v3".into(),
        }
    }
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(120)))
        .http_status_as_error(false)
        .build()
        .into()
}

/// An answer from Google that isn't a success.
#[derive(Debug)]
struct Refused {
    status: u16,
    code: String,
    message: String,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Google said {}: {}", self.status, self.message)
    }
}

impl std::error::Error for Refused {}

fn read(resp: Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> anyhow::Result<Value> {
    let mut resp = resp.context("can't reach Google")?;
    let status = resp.status();
    let text = resp
        .body_mut()
        .read_to_string()
        .context("reading Google's reply")?;
    let v: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    if status.is_success() {
        return Ok(v);
    }
    // Sign-in errors look like {"error": "code", "error_description": "…"} and Drive errors
    // like {"error": {"message": "…"}}.
    let get = |p: &str| v.pointer(p).and_then(Value::as_str).map(str::to_string);
    let code = get("/error").unwrap_or_default();
    let message = get("/error/message")
        .or_else(|| get("/error_description"))
        .unwrap_or_else(|| code.clone());
    Err(Refused {
        status: status.as_u16(),
        code,
        message,
    }
    .into())
}

fn text(v: &Value, key: &str) -> anyhow::Result<String> {
    v.get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| anyhow!("Google's reply has no {key}"))
}

fn random() -> anyhow::Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| anyhow!("no random numbers: {e}"))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes
            .get(i + 1..i + 3)
            .filter(|_| bytes[i] == b'%')
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match hex {
            Some(b) => {
                out.push(b);
                i += 3;
            }
            None => {
                out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Signs in through the browser and saves the account. Blocks until it's done, `cancel` is
/// set, or five minutes pass.
pub fn sign_in(
    client: &Client,
    cancel: &AtomicBool,
    open: impl FnOnce(&str),
) -> anyhow::Result<Account> {
    let account = authorize(client, cancel, open, &Endpoints::default())?;
    account.save().context("saving the Google sign-in")?;
    Ok(account)
}

fn authorize(
    client: &Client,
    cancel: &AtomicBool,
    open: impl FnOnce(&str),
    ends: &Endpoints,
) -> anyhow::Result<Account> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let redirect = format!("http://127.0.0.1:{}", listener.local_addr()?.port());
    let (verifier, state) = (random()?, random()?);
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(&verifier));
    let query = [
        ("client_id", client.id.as_str()),
        ("redirect_uri", &redirect),
        ("response_type", "code"),
        ("scope", SCOPE),
        ("code_challenge", &challenge),
        ("code_challenge_method", "S256"),
        ("state", &state),
        ("access_type", "offline"),
        ("prompt", "consent"),
    ]
    .map(|(k, v)| format!("{k}={}", encode(v)))
    .join("&");
    open(&format!("{}?{query}", ends.auth));

    let code = wait_for_code(&listener, &state, cancel)?;
    let mut form = vec![
        ("client_id", client.id.as_str()),
        ("code", &code),
        ("code_verifier", &verifier),
        ("grant_type", "authorization_code"),
        ("redirect_uri", &redirect),
    ];
    if !client.secret.is_empty() {
        form.push(("client_secret", &client.secret));
    }
    let agent = agent();
    let token = read(agent.post(&ends.token).send_form(form))?;
    ensure!(
        text(&token, "scope")?.split(' ').any(|s| s == SCOPE),
        "Hed wasn't allowed to save files in your Drive"
    );
    let access = text(&token, "access_token")?;
    let about = read(
        agent
            .get(format!("{}/about", ends.drive))
            .query("fields", "user(emailAddress)")
            .header("Authorization", format!("Bearer {access}"))
            .call(),
    )?;
    Ok(Account {
        email: about
            .pointer("/user/emailAddress")
            .and_then(Value::as_str)
            .unwrap_or("Google Drive")
            .to_string(),
        refresh_token: text(&token, "refresh_token")?,
        client_id: client.id.clone(),
        client_secret: client.secret.clone(),
    })
}

/// Waits for Google to send the browser back to this computer with the sign-in code.
fn wait_for_code(
    listener: &TcpListener,
    state: &str,
    cancel: &AtomicBool,
) -> anyhow::Result<String> {
    listener.set_nonblocking(true)?;
    let deadline = Instant::now() + SIGN_IN_TIMEOUT;
    loop {
        ensure!(!cancel.load(Ordering::Relaxed), "sign-in was cancelled");
        ensure!(Instant::now() < deadline, "sign-in took too long");
        let Ok((mut stream, _)) = listener.accept() else {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        // Browsers also open idle connections and ask for an icon: skip whatever isn't the
        // answer to this sign-in.
        let Some(params) = read_query(&mut stream) else {
            continue;
        };
        let get = |key: &str| params.iter().find(|(k, _)| k == key).map(|(_, v)| v);
        if get("state").map(String::as_str) != Some(state) {
            reply(&mut stream, "This page isn't part of a Hed sign-in.");
            continue;
        }
        if let Some(code) = get("code") {
            reply(
                &mut stream,
                "Hed is connected to your Google Drive. You can close this page.",
            );
            return Ok(code.clone());
        }
        reply(
            &mut stream,
            "Hed was not connected. You can close this page.",
        );
        match get("error").map(String::as_str) {
            Some("access_denied") | None => bail!("access was not allowed"),
            Some(e) => bail!("Google said: {e}"),
        }
    }
}

fn read_query(stream: &mut TcpStream) -> Option<Vec<(String, String)>> {
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    let mut data = Vec::new();
    let mut buf = [0u8; 2048];
    while !data.windows(4).any(|w| w == b"\r\n\r\n") && data.len() < 16_384 {
        match stream.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => data.extend_from_slice(&buf[..n]),
        }
    }
    let request = String::from_utf8_lossy(&data);
    let target = request.strip_prefix("GET ")?.split(' ').next()?;
    let (_, query) = target.split_once('?')?;
    Some(
        query
            .split('&')
            .filter_map(|p| p.split_once('='))
            .map(|(k, v)| (decode(k), decode(v)))
            .collect(),
    )
}

fn reply(stream: &mut TcpStream, message: &str) {
    let body = format!(
        "<!doctype html><meta charset=utf-8><title>Hed</title>\
         <body style=\"font:18px system-ui;margin:20vh auto;max-width:28em;text-align:center\">{message}"
    );
    let _ = write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}

/// What gets uploaded for a meeting.
pub struct Upload {
    meeting_id: String,
    name: String,
    series: Option<String>,
    markdown: String,
    pub hash: String,
}

impl Upload {
    pub fn new(m: &Meeting) -> Self {
        let name = format!("{} {}", m.created.format("%Y-%m-%d"), m.title.trim());
        let markdown = m.to_markdown();
        let hash = fingerprint(&[&name, m.series.as_deref().unwrap_or(""), &markdown]);
        Self {
            meeting_id: m.id.clone(),
            name,
            series: m.series.clone(),
            markdown,
            hash,
        }
    }
}

fn fingerprint(parts: &[&str]) -> String {
    let mut sha = Sha256::new();
    for p in parts {
        sha.update((p.len() as u64).to_le_bytes());
        sha.update(p);
    }
    URL_SAFE_NO_PAD.encode(&sha.finalize()[..18])
}

/// Starts the thread that uploads meetings, one at a time.
pub fn start(bus: Bus) -> Sender<Upload> {
    let (tx, rx) = channel();
    std::thread::spawn(move || upload_all(rx, bus));
    tx
}

fn upload_all(rx: Receiver<Upload>, bus: Bus) {
    let mut drive = Drive::new(Endpoints::default());
    for job in rx {
        // Read each time, so nothing is sent after signing out.
        let result = Account::load()
            .ok_or_else(|| anyhow!("no Google account is connected"))
            .and_then(|account| drive.save(&account, &job));
        bus.send(match result {
            Ok(link) => AppEvent::DriveSaved {
                meeting_id: job.meeting_id,
                hash: job.hash,
                link,
            },
            Err(e) => AppEvent::DriveFailed {
                meeting_id: job.meeting_id,
                signed_out: e
                    .downcast_ref::<Refused>()
                    .is_some_and(|r| r.code == "invalid_grant"),
                error: format!("{e:#}"),
            },
        });
    }
}

struct Token {
    refresh: String,
    access: String,
    until: Instant,
}

struct Drive {
    ends: Endpoints,
    agent: ureq::Agent,
    token: Option<Token>,
    /// Files made a moment ago, by account and tag: Drive's search can lag behind.
    recent: Vec<(String, Value, Instant)>,
}

impl Drive {
    fn new(ends: Endpoints) -> Self {
        Self {
            ends,
            agent: agent(),
            token: None,
            recent: Vec::new(),
        }
    }

    fn access(&mut self, account: &Account) -> anyhow::Result<String> {
        if let Some(t) = &self.token
            && t.refresh == account.refresh_token
            && Instant::now() < t.until
        {
            return Ok(t.access.clone());
        }
        let mut form = vec![
            ("client_id", account.client_id.as_str()),
            ("grant_type", "refresh_token"),
            ("refresh_token", &account.refresh_token),
        ];
        if !account.client_secret.is_empty() {
            form.push(("client_secret", &account.client_secret));
        }
        let v = read(self.agent.post(&self.ends.token).send_form(form))?;
        let access = text(&v, "access_token")?;
        let secs = v.get("expires_in").and_then(Value::as_u64).unwrap_or(600);
        self.token = Some(Token {
            refresh: account.refresh_token.clone(),
            access: access.clone(),
            until: Instant::now() + Duration::from_secs(secs.saturating_sub(120)),
        });
        Ok(access)
    }

    /// Creates or updates the meeting's document and returns its link.
    fn save(&mut self, account: &Account, job: &Upload) -> anyhow::Result<Option<String>> {
        let auth = format!("Bearer {}", self.access(account)?);
        let result = self.save_with(account, &auth, job);
        if let Err(e) = &result
            && let Some(r) = e.downcast_ref::<Refused>()
        {
            match r.status {
                401 => self.token = None,
                404 => self.recent.clear(),
                _ => {}
            }
        }
        result
    }

    fn save_with(
        &mut self,
        account: &Account,
        auth: &str,
        job: &Upload,
    ) -> anyhow::Result<Option<String>> {
        let mut folder = self.folder(account, auth, "root", "Hed", None)?;
        if let Some(series) = &job.series {
            let tag = format!("series-{}", fingerprint(&[series]));
            folder = self.folder(account, auth, &tag, series, Some(&folder))?;
        }
        let tag = format!("meeting-{}", job.meeting_id);
        let mut meta = json!({
            "name": job.name,
            "appProperties": {"hed": tag, "hedFolder": folder},
        });
        let existing = self.find(account, auth, &tag)?;
        let mut req = match &existing {
            Some(file) => {
                let id = text(file, "id")?;
                let mut req = self.agent.patch(format!("{}/files/{id}", self.ends.upload));
                // Move it only when its series changed, not when the person moved it in Drive.
                let filed = file
                    .pointer("/appProperties/hedFolder")
                    .and_then(Value::as_str);
                if filed.is_some_and(|f| f != folder) {
                    let old: Vec<&str> = file
                        .get("parents")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .filter(|p| *p != folder)
                        .collect();
                    req = req.query("addParents", &folder);
                    if !old.is_empty() {
                        req = req.query("removeParents", old.join(","));
                    }
                }
                req
            }
            None => {
                meta["mimeType"] = DOC.into();
                meta["parents"] = json!([folder]);
                self.agent.post(format!("{}/files", self.ends.upload))
            }
        };
        let boundary = random()?;
        req = req
            .query("uploadType", "multipart")
            .query("fields", "id,webViewLink,parents,appProperties")
            .header("Authorization", auth)
            .header(
                "Content-Type",
                format!("multipart/related; boundary={boundary}"),
            );
        let body = format!(
            "--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{meta}\r\n\
             --{boundary}\r\nContent-Type: text/markdown; charset=UTF-8\r\n\r\n{}\r\n--{boundary}--\r\n",
            job.markdown
        );
        let file = read(req.send(body))?;
        if existing.is_none() {
            self.remember(account, &tag, file.clone());
        }
        Ok(file
            .get("webViewLink")
            .and_then(Value::as_str)
            .map(str::to_string))
    }

    fn remember(&mut self, account: &Account, tag: &str, file: Value) {
        let key = format!("{} {tag}", account.refresh_token);
        self.recent.push((key, file, Instant::now()));
    }

    /// Finds a file Hed made by its tag, so it's found even after being renamed or moved.
    fn find(&mut self, account: &Account, auth: &str, tag: &str) -> anyhow::Result<Option<Value>> {
        let q = format!("appProperties has {{ key='hed' and value='{tag}' }} and trashed = false");
        let v = read(
            self.agent
                .get(format!("{}/files", self.ends.drive))
                .query("q", q)
                .query("orderBy", "createdTime")
                .query("fields", "files(id,parents,appProperties)")
                .header("Authorization", auth)
                .call(),
        )?;
        if let Some(file) = v.pointer("/files/0") {
            return Ok(Some(file.clone()));
        }
        self.recent
            .retain(|(_, _, at)| at.elapsed() < Duration::from_secs(60));
        let key = format!("{} {tag}", account.refresh_token);
        Ok(self
            .recent
            .iter()
            .find(|(k, _, _)| *k == key)
            .map(|(_, file, _)| file.clone()))
    }

    fn folder(
        &mut self,
        account: &Account,
        auth: &str,
        tag: &str,
        name: &str,
        parent: Option<&str>,
    ) -> anyhow::Result<String> {
        if let Some(found) = self.find(account, auth, tag)? {
            return text(&found, "id");
        }
        let mut meta = json!({
            "name": name,
            "mimeType": FOLDER,
            "appProperties": {"hed": tag},
        });
        if let Some(parent) = parent {
            meta["parents"] = json!([parent]);
        }
        let made = read(
            self.agent
                .post(format!("{}/files", self.ends.drive))
                .query("fields", "id")
                .header("Authorization", auth)
                .send_json(&meta),
        )?;
        let id = text(&made, "id")?;
        self.remember(account, tag, made);
        Ok(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    /// A stand-in for Google: answers the sign-in and Drive calls and records each request.
    fn fake_google() -> (Endpoints, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let log = Arc::new(Mutex::new(Vec::new()));
        let seen = log.clone();
        std::thread::spawn(move || {
            let mut files: Vec<Value> = Vec::new();
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let request = read_request(&mut stream);
                let line = decode(request.lines().next().unwrap());
                let body = request.split_once("\r\n\r\n").unwrap().1.to_string();
                let (status, answer) = if line.contains("/token") {
                    if body.contains("refresh_token=revoked") {
                        (400, json!({"error": "invalid_grant"}))
                    } else {
                        (
                            200,
                            json!({"access_token": "at", "refresh_token": "rt",
                                   "expires_in": 3600, "scope": SCOPE}),
                        )
                    }
                } else if line.contains("/about") {
                    (200, json!({"user": {"emailAddress": "me@example.com"}}))
                } else if line.starts_with("GET /drive/files") {
                    let found: Vec<&Value> = files
                        .iter()
                        .filter(|f| {
                            let tag = f.pointer("/appProperties/hed").unwrap();
                            line.contains(&format!("value='{}'", tag.as_str().unwrap()))
                        })
                        .collect();
                    (200, json!({"files": found}))
                } else if line.starts_with("POST") {
                    // The metadata is the whole body, or the first JSON part of it.
                    let at = body.find('{').expect("metadata");
                    let mut file: Value = serde_json::Deserializer::from_str(&body[at..])
                        .into_iter()
                        .next()
                        .unwrap()
                        .unwrap();
                    file["id"] = format!("file{}", files.len()).into();
                    file["webViewLink"] = "https://docs.google.com/x".into();
                    files.push(file.clone());
                    (200, file)
                } else {
                    (200, json!({"id": "patched"}))
                };
                seen.lock().unwrap().push(format!("{line}\n{body}"));
                let answer = answer.to_string();
                write!(
                    stream,
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                    answer.len()
                )
                .unwrap();
            }
        });
        let ends = Endpoints {
            auth: format!("{base}/auth"),
            token: format!("{base}/token"),
            revoke: format!("{base}/revoke"),
            drive: format!("{base}/drive"),
            upload: format!("{base}/upload"),
        };
        (ends, log)
    }

    fn read_request(stream: &mut TcpStream) -> String {
        let mut data = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            let n = stream.read(&mut buf).unwrap();
            data.extend_from_slice(&buf[..n]);
            let s = String::from_utf8_lossy(&data).into_owned();
            if let Some((head, body)) = s.split_once("\r\n\r\n") {
                let want: usize = head
                    .lines()
                    .find_map(|l| {
                        l.to_lowercase()
                            .strip_prefix("content-length: ")
                            .map(|n| n.trim().parse().unwrap())
                    })
                    .unwrap_or(0);
                if body.len() >= want {
                    return s;
                }
            }
            assert!(n > 0, "request ended early");
        }
    }

    fn account(refresh: &str) -> Account {
        Account {
            email: "me@example.com".into(),
            refresh_token: refresh.into(),
            client_id: "id".into(),
            client_secret: "s".into(),
        }
    }

    #[test]
    fn sign_in_checks_state_and_exchanges_the_code_with_pkce() {
        let (ends, log) = fake_google();
        let client = Client {
            id: "my id".into(),
            secret: "s".into(),
        };
        let account = authorize(
            &client,
            &AtomicBool::new(false),
            |url| {
                let url = url.to_string();
                std::thread::spawn(move || {
                    let get = |key: &str| {
                        let at = url.find(&format!("{key}=")).unwrap() + key.len() + 1;
                        decode(url[at..].split('&').next().unwrap())
                    };
                    assert_eq!(get("client_id"), "my id");
                    assert_eq!(get("scope"), SCOPE);
                    let back = get("redirect_uri");
                    let agent = agent();
                    // An icon request and a forged answer must not end the sign-in.
                    let _ = agent.get(format!("{back}/favicon.ico")).call();
                    let _ = agent.get(format!("{back}/?state=bad&code=evil")).call();
                    let state = get("state");
                    let _ = agent
                        .get(format!("{back}/?state={state}&code=4%2F0A"))
                        .call();
                });
            },
            &ends,
        )
        .unwrap();
        assert_eq!(account.email, "me@example.com");
        assert_eq!(account.refresh_token, "rt");
        let log = log.lock().unwrap();
        assert!(log[0].contains("code=4%2F0A"), "{}", log[0]);
        assert!(log[0].contains("code_verifier="));
        assert!(!log.iter().any(|l| l.contains("evil")));
    }

    #[test]
    fn sign_in_can_be_cancelled() {
        let (ends, _) = fake_google();
        let client = Client {
            id: "id".into(),
            secret: String::new(),
        };
        let e = authorize(&client, &AtomicBool::new(true), |_| {}, &ends).unwrap_err();
        assert!(e.to_string().contains("cancelled"));
    }

    #[test]
    fn a_meeting_is_created_once_then_updated_and_moved_with_its_series() {
        let (ends, log) = fake_google();
        let mut drive = Drive::new(ends);
        let mut m = Meeting::new();
        m.title = "תכנון".into();
        m.notes = "budget".into();
        let link = drive.save(&account("rt"), &Upload::new(&m)).unwrap();
        assert_eq!(link.as_deref(), Some("https://docs.google.com/x"));

        m.series = Some("Weekly".into());
        drive.save(&account("rt"), &Upload::new(&m)).unwrap();
        let log = log.lock().unwrap();
        let made: Vec<&String> = log.iter().filter(|l| l.starts_with("POST")).collect();
        // One sign-in, the Hed folder, the document, and the series folder.
        assert_eq!(made.len(), 4, "{made:#?}");
        assert!(made[2].contains("תכנון") && made[2].contains("budget"));
        assert!(made[2].contains(DOC));
        assert!(made[3].contains("Weekly") && made[3].contains("\"file0\""));
        let patch = log.iter().find(|l| l.starts_with("PATCH")).unwrap();
        assert!(patch.starts_with("PATCH /upload/files/file1?"), "{patch}");
        assert!(patch.contains("addParents=file2") && patch.contains("removeParents=file0"));
    }

    #[test]
    fn a_revoked_sign_in_is_recognised() {
        let (ends, _) = fake_google();
        let e = Drive::new(ends)
            .save(&account("revoked"), &Upload::new(&Meeting::new()))
            .unwrap_err();
        assert_eq!(e.downcast_ref::<Refused>().unwrap().code, "invalid_grant");
    }

    #[test]
    fn the_fingerprint_follows_what_is_uploaded() {
        let mut m = Meeting::new();
        let before = Upload::new(&m).hash;
        m.drive_hash = Some("x".into());
        assert_eq!(Upload::new(&m).hash, before);
        m.series = Some("Weekly".into());
        assert_ne!(Upload::new(&m).hash, before);
    }
}
