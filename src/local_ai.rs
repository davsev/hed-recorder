//! The AI built into Hed: a llama.cpp server that comes with the app, and a Gemma model it
//! downloads once. Everything it reads and writes stays on this computer.

use std::io::{Read, Seek, SeekFrom, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use anyhow::{Context as _, anyhow, bail, ensure};
use sha2::{Digest, Sha256};

use crate::bus::{AppEvent, Bus};
use crate::lang::t;
use crate::settings::models_dir;

/// The "server address" in the settings that means the built-in AI.
pub const ADDRESS: &str = "built-in";

/// How much text the model can hold at once, in tokens.
pub const CONTEXT: usize = 32_768;

pub struct Model {
    pub id: &'static str,
    pub name: &'static str,
    file: &'static str,
    /// Where the file is, pinned to one revision.
    url: &'static str,
    pub bytes: u64,
    sha256: &'static str,
}

/// Google's Gemma 4 (Apache-2.0), as published by the llama.cpp project.
pub const MODELS: [Model; 2] = [
    Model {
        id: "gemma-4-e4b",
        name: "Gemma 4 E4B",
        file: "gemma-4-E4B-it-Q4_0.gguf",
        url: "https://huggingface.co/ggml-org/gemma-4-E4B-it-GGUF/resolve/1288d42c1f05addc1e3d947f29c8a5669c25182f/gemma-4-E4B-it-Q4_0.gguf",
        bytes: 4_590_807_392,
        sha256: "a555b900214b477d8880e7832e0b8925e139b0159640036b09fe472b6f2097f2",
    },
    Model {
        id: "gemma-4-e2b",
        name: "Gemma 4 E2B",
        file: "gemma-4-E2B-it-Q4_0.gguf",
        url: "https://huggingface.co/ggml-org/gemma-4-E2B-it-GGUF/resolve/64ef033dc9f85a88f88e70cceb0a7457366bea64/gemma-4-E2B-it-Q4_0.gguf",
        bytes: 2_841_481_184,
        sha256: "8e30dff3ac4c8434c49a7036fa15564bdbb6044e42bf04550bf1a096ad7e6a52",
    },
];

impl Model {
    pub fn find(id: &str) -> Option<&'static Model> {
        MODELS.iter().find(|m| m.id == id)
    }

    /// The better model where it fits next to a browser and a call, the light one elsewhere.
    pub fn for_this_computer() -> &'static Model {
        let mut system = sysinfo::System::new();
        system.refresh_memory();
        Self::for_memory(system.total_memory())
    }

    fn for_memory(bytes: u64) -> &'static Model {
        if bytes >= 12_000_000_000 {
            &MODELS[0]
        } else {
            &MODELS[1]
        }
    }

    pub fn size(&self) -> String {
        format!("{:.1} GB", self.bytes as f64 / 1e9)
    }

    pub fn path(&self) -> PathBuf {
        models_dir().join(self.file)
    }

    pub fn is_downloaded(&self) -> bool {
        self.path().metadata().is_ok_and(|m| m.len() == self.bytes)
    }

    /// Downloads the model in the background, going on from where an earlier try stopped.
    /// Setting the returned flag stops it.
    pub fn download(&'static self, bus: Bus) -> Arc<AtomicBool> {
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        std::thread::spawn(move || {
            // A stopped download may still be waiting for the network; never write beside it.
            static ONE: Mutex<()> = Mutex::new(());
            let _one = lock(&ONE);
            let progress = |done| bus.send(AppEvent::AiProgress { id: self.id, done });
            let result = fetch(
                self.url,
                &self.path(),
                self.bytes,
                self.sha256,
                &stop,
                progress,
            );
            if !stop.load(Ordering::Relaxed) {
                bus.send(AppEvent::AiReady(result.map_err(|e| format!("{e:#}"))));
            }
        });
        cancel
    }
}

/// Bytes asked for at a time. Small pieces notice a stalled connection, and are cheap to redo.
const PIECE: u64 = 32 << 20;
const TRIES: u32 = 5;

/// Downloads `url` to `dest` in pieces, and checks the result before giving it its name.
fn fetch(
    url: &str,
    dest: &Path,
    size: u64,
    sha256: &str,
    cancel: &AtomicBool,
    progress: impl Fn(u64),
) -> anyhow::Result<()> {
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let part = dest.with_extension("part");
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .read(true)
        .append(true)
        .open(&part)?;
    if file.metadata()?.len() > size {
        file.set_len(0)?;
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(300)))
        .build()
        .into();
    let mut failures = 0;
    loop {
        let before = file.metadata()?.len();
        progress(before);
        if before == size {
            break;
        }
        let result = piece(&agent, url, &mut file, size, cancel, &progress);
        if cancel.load(Ordering::Relaxed) {
            bail!("stopped");
        }
        match result {
            Ok(()) => failures = 0,
            // A full disk won't get better by trying again.
            Err(Failure::Disk(e)) => return Err(e.into()),
            Err(Failure::Network(e)) => {
                let moved = file.metadata()?.len() > before;
                failures = if moved { 1 } else { failures + 1 };
                if failures >= TRIES {
                    return Err(e);
                }
                std::thread::sleep(Duration::from_secs(1 << failures));
            }
        }
    }
    file.seek(SeekFrom::Start(0))?;
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    drop(file);
    let found: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if found != sha256 {
        std::fs::remove_file(&part)?;
        bail!(t(
            "the downloaded file is damaged, please try again",
            "הקובץ שהורד פגום, צריך לנסות שוב"
        ));
    }
    std::fs::rename(&part, dest)?;
    Ok(())
}

enum Failure {
    Network(anyhow::Error),
    Disk(std::io::Error),
}

/// Adds the next piece of the download to the end of `file`.
fn piece(
    agent: &ureq::Agent,
    url: &str,
    file: &mut std::fs::File,
    size: u64,
    cancel: &AtomicBool,
    progress: &impl Fn(u64),
) -> Result<(), Failure> {
    let network = |e: anyhow::Error| Failure::Network(e);
    let mut done = file.metadata().map_err(Failure::Disk)?.len();
    let end = (done + PIECE).min(size);
    let mut resp = agent
        .get(url)
        .header("Range", &format!("bytes={done}-{}", end - 1))
        .call()
        .map_err(|e| network(e.into()))?;
    if resp.status() != 206 {
        return Err(network(anyhow!(
            "the server answered {} instead of a part of the file",
            resp.status()
        )));
    }
    let mut reader = resp.body_mut().as_reader();
    let mut buf = vec![0u8; 1 << 16];
    let mut reported = done;
    while done < end && !cancel.load(Ordering::Relaxed) {
        let n = reader.read(&mut buf).map_err(|e| network(e.into()))?;
        if n == 0 {
            return Err(network(anyhow!("the connection closed early")));
        }
        let n = n.min((end - done) as usize);
        file.write_all(&buf[..n]).map_err(Failure::Disk)?;
        done += n as u64;
        if done - reported > 2_000_000 {
            reported = done;
            progress(done);
        }
    }
    Ok(())
}

struct Server {
    child: Child,
    model: &'static str,
    port: u16,
    key: String,
}

static SERVER: Mutex<Option<Server>> = Mutex::new(None);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// The llama.cpp server that is packaged next to Hed itself.
fn program() -> anyhow::Result<PathBuf> {
    if let Some(path) = std::env::var_os("HED_LLAMA_SERVER") {
        return Ok(path.into());
    }
    let path = std::env::current_exe()?
        .with_file_name(format!("llama-server{}", std::env::consts::EXE_SUFFIX));
    ensure!(
        path.exists(),
        t(
            "The built-in AI is missing: the llama-server file has to be in the same folder as Hed",
            "ה-AI המובנה חסר: הקובץ llama-server צריך להיות באותה תיקייה עם Hed"
        )
    );
    Ok(path)
}

/// Starts the AI if it isn't running. Returns its address and the key it asks for.
pub fn start(model: &str) -> anyhow::Result<(String, String)> {
    let model = Model::find(model).ok_or_else(|| anyhow!("unknown built-in model {model}"))?;
    ensure!(
        model.is_downloaded(),
        t(
            "The built-in AI isn't downloaded yet. Settings, AI notes has the download button",
            "ה-AI המובנה עוד לא הורד. כפתור ההורדה נמצא בהגדרות, סיכום עם AI"
        )
    );
    let mut running = lock(&SERVER);
    let alive = running
        .as_mut()
        .is_some_and(|s| s.model == model.id && matches!(s.child.try_wait(), Ok(None)));
    if !alive {
        if let Some(old) = running.take() {
            end(old);
        }
        *running = Some(launch(model)?);
    }
    let s = running.as_ref().context("the built-in AI stopped")?;
    Ok((format!("http://127.0.0.1:{}", s.port), s.key.clone()))
}

fn launch(model: &'static Model) -> anyhow::Result<Server> {
    let program = program()?;
    end_leftovers(&program);
    // A free port: the system picks one, and the AI takes it over.
    let port = TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
    let mut secret = [0u8; 24];
    getrandom::fill(&mut secret).map_err(|e| anyhow!("{e}"))?;
    let key: String = secret.iter().map(|b| format!("{b:02x}")).collect();
    let log = models_dir().join("ai.log");
    let mut command = Command::new(program);
    command
        .arg("--model")
        .arg(model.path())
        .args(["--host", "127.0.0.1", "--port", &port.to_string()])
        .args(["--ctx-size", &CONTEXT.to_string(), "--parallel", "1"])
        // The default keeps up to 8 GB of old prompts in memory.
        .args(["--cache-ram", "0"])
        .args(["--reasoning", "off", "--offline"])
        // Gives the memory back between meetings.
        .args(["--sleep-idle-seconds", "300"])
        // Only Hed can use it, not other programs or web pages.
        .env("LLAMA_API_KEY", &key)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(std::fs::File::create(&log)?);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let child = command.spawn().context("starting the built-in AI")?;
    let mut server = Server {
        child,
        model: model.id,
        port,
        key,
    };
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(5)))
        .proxy(None)
        .build()
        .into();
    let health = format!("http://127.0.0.1:{port}/health");
    let started = Instant::now();
    loop {
        if agent.get(&health).call().is_ok() {
            return Ok(server);
        }
        let stopped = server.child.try_wait()?;
        if stopped.is_none() && started.elapsed() < Duration::from_secs(300) {
            std::thread::sleep(Duration::from_millis(200));
            continue;
        }
        end(server);
        let why = stopped.map_or("no answer".into(), |s| s.to_string());
        bail!(crate::tr!(
            "The built-in AI didn't start ({why}). Details are in {}",
            "ה-AI המובנה לא עלה ({why}). הפרטים בקובץ \u{2066}{}\u{2069}",
            log.display()
        ));
    }
}

fn end(mut server: Server) {
    let _ = server.child.kill();
    let _ = server.child.wait();
}

/// Ends servers left behind by a Hed that crashed or was forced to quit.
fn end_leftovers(program: &Path) {
    let Ok(hed) = std::env::current_exe() else {
        return;
    };
    let mut system = sysinfo::System::new();
    system.refresh_processes_specifics(
        sysinfo::ProcessesToUpdate::All,
        true,
        sysinfo::ProcessRefreshKind::nothing().with_exe(sysinfo::UpdateKind::Always),
    );
    for process in system.processes().values() {
        let parent = process.parent().and_then(|id| system.process(id));
        // Threads are listed on Linux too, and share their process's program.
        if process.thread_kind().is_none()
            && process.exe() == Some(program)
            && parent.and_then(|p| p.exe()) != Some(&hed)
        {
            process.kill();
        }
    }
}

/// Stops the AI, when Hed closes.
pub fn stop() {
    if let Some(server) = lock(&SERVER).take() {
        end(server);
    }
}

/// Whether Ollama answers on this computer.
pub fn ollama_answers() -> bool {
    let address = ([127, 0, 0, 1], 11434).into();
    std::net::TcpStream::connect_timeout(&address, Duration::from_millis(300)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::sync::atomic::AtomicU32;

    /// Serves `data` in ranges. The first answer breaks off half way.
    fn serve(data: Vec<u8>) -> (String, Arc<AtomicU32>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/model", listener.local_addr().unwrap());
        let count = Arc::new(AtomicU32::new(0));
        let requests = count.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut range = None;
                for line in BufReader::new(stream.try_clone().unwrap()).lines() {
                    let line = line.unwrap().to_lowercase();
                    if let Some(r) = line.strip_prefix("range: bytes=") {
                        let (from, to) = r.split_once('-').unwrap();
                        range = Some((
                            from.parse::<usize>().unwrap(),
                            to.parse::<usize>().unwrap() + 1,
                        ));
                    }
                    if line.is_empty() {
                        break;
                    }
                }
                let (from, to) = range.expect("asks for a range");
                let head = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    to - from
                );
                stream.write_all(head.as_bytes()).unwrap();
                let first = requests.fetch_add(1, Ordering::Relaxed) == 0;
                let to = if first { from + (to - from) / 2 } else { to };
                let _ = stream.write_all(&data[from..to]);
            }
        });
        (url, count)
    }

    fn sha(data: &[u8]) -> String {
        Sha256::digest(data)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("hed-ai-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_broken_download_goes_on_where_it_stopped() {
        let data: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        let (url, requests) = serve(data.clone());
        let dest = folder("resume").join("model.gguf");
        let go = AtomicBool::new(false);
        fetch(&url, &dest, data.len() as u64, &sha(&data), &go, |_| {}).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), data);
        assert_eq!(requests.load(Ordering::Relaxed), 2);
        assert!(!dest.with_extension("part").exists());
    }

    #[test]
    fn a_damaged_download_is_thrown_away() {
        let data = vec![7u8; 50_000];
        let (url, _) = serve(data.clone());
        let dest = folder("damaged").join("model.gguf");
        let go = AtomicBool::new(false);
        assert!(fetch(&url, &dest, 50_000, &sha(b"other"), &go, |_| {}).is_err());
        assert!(!dest.exists() && !dest.with_extension("part").exists());
    }

    #[test]
    fn a_stopped_download_keeps_what_it_has() {
        let data = vec![7u8; 50_000];
        let (url, _) = serve(data.clone());
        let dest = folder("stopped").join("model.gguf");
        std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
        std::fs::write(dest.with_extension("part"), &data[..1000]).unwrap();
        let stop = AtomicBool::new(true);
        assert!(fetch(&url, &dest, 50_000, &sha(&data), &stop, |_| {}).is_err());
        assert_eq!(dest.with_extension("part").metadata().unwrap().len(), 1000);
    }

    #[test]
    fn small_computers_get_the_light_model() {
        assert_eq!(Model::for_memory(8 << 30).id, "gemma-4-e2b");
        assert_eq!(Model::for_memory(16 << 30).id, "gemma-4-e4b");
    }
}
