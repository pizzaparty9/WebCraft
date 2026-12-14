//! The AI Assistant: connects to a local Ollama server or any remote
//! OpenAI-compatible endpoint and generates a complete small website into the
//! current workspace. Like the test website it ships an offline demo
//! generator so it works with no keys, no network and no account, plus a
//! pre-build snapshot so one click restores the files it touched.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::time::Duration;

use crate::stream::{self, StreamEvent, StreamRequest};

pub use crate::stream::wait_words;

pub struct AiState {
    pub provider: u8,
    pub ollama_host: String,
    pub ollama_model: String,
    pub remote_base: String,
    pub remote_model: String,
    pub remote_key: String,
    pub prompt: String,
    pub status: String,
    pub status_kind: u8, // 0 neutral, 1 ok, 2 busy, 3 error
    /// A website-building request streaming from the model.
    pub pending: Option<Receiver<StreamEvent>>,
    /// The reasoning and the reply as they arrive, shown live in the window.
    pub live_think: String,
    pub live_text: String,
    /// 0 waiting for the first token, 1 thinking, 2 writing.
    pub live_phase: u8,
    /// Seconds of server silence allowed before the request gives up. Saved,
    /// so a slow local model keeps its long limit between launches.
    pub timeout_secs: u64,
    /// Ask Ollama thinking models for their reasoning as well as the answer.
    pub think: bool,
    pub snapshot: Vec<(PathBuf, Option<Vec<u8>>)>,
    pub snapshot_label: String,
    /// Short, non-blocking activity lines shown under the status message.
    pub log: Vec<String>,
    /// When the in-flight request started, for the elapsed-time read-out.
    pub started: Option<std::time::Instant>,
    /// Model names the server last offered. Remembered on disk, so the drop
    /// down still has entries when the server is asleep.
    pub ollama_models: Vec<String>,
    pub remote_models: Vec<String>,
    /// A model-list request running on a background thread.
    pub model_pending: Option<Receiver<Result<(u8, Vec<String>), String>>>,
    /// One-line outcome shown under the model drop down.
    pub model_note: String,
    /// Which provider the note belongs to.
    pub model_note_for: u8,
    /// Which provider (1 or 2) this launch has already asked for a list.
    /// 0 means none yet.
    pub model_tried_for: u8,
    /// The folder chosen for the next AI website. Empty means the site that
    /// is currently open, which is also where older builds went.
    pub save_dir: String,
    /// The folder the last finished website was written into, shown in the
    /// assistant so its location is never a mystery.
    pub last_saved: Option<PathBuf>,
    /// Destination for a request that is still streaming, so the reply lands
    /// in the folder the person confirmed even if they keep editing elsewhere.
    pub pending_dir: Option<PathBuf>,
}

impl AiState {
    /// Append one line to the assistant's activity log, oldest first.
    pub fn push_log(&mut self, line: impl Into<String>) {
        let stamp = self
            .started
            .map(|s| format!("{:>3}s ", s.elapsed().as_secs()))
            .unwrap_or_else(|| "--  ".to_string());
        self.log.push(format!("{stamp}{}", line.into()));
        if self.log.len() > 40 {
            self.log.remove(0);
        }
    }
}

impl Default for AiState {
    fn default() -> Self {
        Self {
            provider: 0,
            ollama_host: "http://10.10.10.4:30068".into(),
            ollama_model: "qwen4-35b-32k:latest".into(),
            remote_base: "https://api.openai.com/v1".into(),
            remote_model: "gpt-4o-mini".into(),
            remote_key: String::new(),
            prompt: String::new(),
            status: "Offline demo is selected — no keys or network needed.".into(),
            status_kind: 0,
            pending: None,
            live_think: String::new(),
            live_text: String::new(),
            live_phase: 0,
            timeout_secs: 30 * 60,
            think: true,
            snapshot: Vec::new(),
            snapshot_label: String::new(),
            log: Vec::new(),
            started: None,
            ollama_models: Vec::new(),
            remote_models: Vec::new(),
            model_pending: None,
            model_note: String::new(),
            model_note_for: 0,
            model_tried_for: 0,
            save_dir: String::new(),
            last_saved: None,
            pending_dir: None,
        }
    }
}

fn settings_file(config_dir: &Path) -> PathBuf {
    config_dir.join("webcraft-ai.json")
}

#[derive(serde::Serialize, serde::Deserialize, Default)]
#[serde(default)]
struct AiSettings {
    provider: u8,
    ollama_host: String,
    ollama_model: String,
    remote_base: String,
    remote_model: String,
    remote_key: String,
    /// Last model list each provider offered, so the drop down still works
    /// when the server is offline.
    ollama_models: Vec<String>,
    remote_models: Vec<String>,
    /// Server silence allowed during one request, in seconds.
    #[serde(default = "default_timeout")]
    timeout_secs: u64,
    /// Whether to ask for and show the model's thinking.
    #[serde(default = "default_true")]
    think: bool,
    /// The folder the person last chose for an AI website.
    #[serde(default)]
    save_dir: String,
    /// The folder the last finished AI website was written into.
    #[serde(default)]
    last_saved: String,
}

fn default_timeout() -> u64 {
    30 * 60
}

fn default_true() -> bool {
    true
}

impl AiState {
    pub fn load(config_dir: &Path) -> Self {
        let mut ai = Self::default();
        if let Ok(text) = std::fs::read_to_string(settings_file(config_dir)) {
            if let Ok(s) = serde_json::from_str::<AiSettings>(&text) {
                ai.provider = s.provider.min(2);
                if !s.ollama_host.is_empty() {
                    ai.ollama_host = s.ollama_host;
                }
                if !s.ollama_model.is_empty() {
                    ai.ollama_model = s.ollama_model;
                }
                if !s.remote_base.is_empty() {
                    ai.remote_base = s.remote_base;
                }
                if !s.remote_model.is_empty() {
                    ai.remote_model = s.remote_model;
                }
                ai.remote_key = s.remote_key;
                ai.ollama_models = s.ollama_models;
                ai.remote_models = s.remote_models;
                ai.timeout_secs = s.timeout_secs.clamp(60, 4 * 3600);
                ai.think = s.think;
                ai.save_dir = s.save_dir;
                ai.last_saved = if s.last_saved.trim().is_empty() {
                    None
                } else {
                    Some(PathBuf::from(s.last_saved))
                };
                ai.status = match ai.provider {
                    1 => format!(
                        "Ollama selected. Check server & model to see whether `{}` is ready.",
                        ai.ollama_model
                    ),
                    2 => format!(
                        "Remote API selected. Check server & model to see whether `{}` is listed.",
                        ai.remote_model
                    ),
                    _ => "Offline demo is selected — no keys or network needed.".into(),
                };
            }
        }
        ai
    }

    pub fn save(&self, config_dir: &Path) {
        let _ = std::fs::create_dir_all(config_dir);
        let s = AiSettings {
            provider: self.provider,
            ollama_host: self.ollama_host.clone(),
            ollama_model: self.ollama_model.clone(),
            remote_base: self.remote_base.clone(),
            remote_model: self.remote_model.clone(),
            remote_key: self.remote_key.clone(),
            ollama_models: self.ollama_models.clone(),
            remote_models: self.remote_models.clone(),
            timeout_secs: self.timeout_secs,
            think: self.think,
            save_dir: self.save_dir.clone(),
            last_saved: self
                .last_saved
                .as_ref()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
        };
        if let Ok(text) = serde_json::to_string_pretty(&s) {
            let _ = std::fs::write(settings_file(config_dir), text);
        }
    }

    pub fn provider_name(&self) -> &'static str {
        match self.provider {
            1 => "Ollama",
            2 => "Remote API",
            _ => "Offline demo",
        }
    }

    /// The folder the next website will be saved in. An empty choice means
    /// the site that is open; a typed relative name is placed inside it.
    pub fn resolve_dir(&self, fallback: &Path) -> PathBuf {
        let raw = self.save_dir.trim().trim_matches('"');
        if raw.is_empty() {
            return fallback.to_path_buf();
        }
        let path = Path::new(raw);
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            fallback.join(path)
        }
    }

    /// Whether a chosen model appears in the server's pulled list. Ollama
    /// treats `name` and `name:latest` as the same model.
    pub fn model_is_listed(model: &str, names: &[String]) -> bool {
        let normal = |name: &str| name.trim().trim_end_matches(":latest").to_lowercase();
        let wanted = normal(model);
        !wanted.is_empty() && names.iter().any(|name| normal(name) == wanted)
    }

    /// The cached model names for one provider, alphabetically sorted.
    pub fn models_for(&self, provider: u8) -> &[String] {
        if provider == 2 {
            &self.remote_models
        } else {
            &self.ollama_models
        }
    }

    /// Ask the selected server for its model list once per launch. A saved
    /// list is shown immediately; this refreshes it when the window opens.
    pub fn ensure_models(&mut self) {
        self.ensure_models_for(self.provider);
    }

    /// The same, for a window that names the provider itself (the chat uses
    /// Ollama whenever the remote API is not selected).
    pub fn ensure_models_for(&mut self, provider: u8) {
        if provider != 0 && self.model_tried_for != provider {
            self.refresh_models_for(provider);
        }
    }

    /// Start a background request for the models the current server offers.
    pub fn refresh_models(&mut self) {
        self.refresh_models_for(self.provider);
    }

    /// Ollama answers `/api/tags`; an OpenAI-compatible API answers `/models`.
    pub fn refresh_models_for(&mut self, provider: u8) {
        if provider == 0 || self.model_pending.is_some() {
            return;
        }
        self.model_tried_for = provider;
        self.model_note_for = provider;
        self.model_note = "Asking the server which models it offers…".into();
        self.push_log(if provider == 2 {
            format!(
                "GET {}/models · reading the model list",
                self.remote_base.trim_end_matches('/')
            )
        } else {
            format!(
                "GET {}/api/tags · reading the model list",
                self.ollama_host.trim_end_matches('/')
            )
        });

        let ollama_host = self.ollama_host.trim_end_matches('/').to_string();
        let remote_base = self.remote_base.trim_end_matches('/').to_string();
        let remote_key = self.remote_key.trim().to_string();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let out = (|| -> Result<(u8, Vec<String>), String> {
                let body = if provider == 2 {
                    let mut req = ureq::get(&format!("{remote_base}/models"))
                        .timeout(std::time::Duration::from_secs(20))
                        .set("Content-Type", "application/json");
                    if !remote_key.is_empty() {
                        req = req.set("Authorization", &format!("Bearer {remote_key}"));
                    }
                    let resp = req
                        .call()
                        .map_err(|e| format!("Could not list models at {remote_base} ({e})."))?;
                    resp.into_string()
                        .map_err(|e| format!("Could not read the model list: {e}"))?
                } else {
                    let resp = ureq::get(&format!("{ollama_host}/api/tags"))
                        .timeout(std::time::Duration::from_secs(20))
                        .call()
                        .map_err(|e| format!("Could not list models at {ollama_host} ({e})."))?;
                    resp.into_string()
                        .map_err(|e| format!("Could not read the model list: {e}"))?
                };
                let models = parse_models(provider, &body)?;
                Ok((provider, models))
            })();
            let _ = tx.send(out);
        });
        self.model_pending = Some(rx);
    }

    /// Collect a finished model-list request. `None` while it is still
    /// running; `Some` once it succeeded or failed.
    pub fn poll_models(&mut self) -> Option<Result<String, String>> {
        let rx = self.model_pending.take()?;
        match rx.try_recv() {
            Ok(Ok((provider, models))) => {
                if provider == 2 {
                    self.remote_models = models;
                } else {
                    self.ollama_models = models;
                }
                let count = self.models_for(provider).len();
                let note = format!(
                    "{count} model{} found. Choose one, or type a name.",
                    if count == 1 { "" } else { "s" }
                );
                self.model_note = note.clone();
                self.model_note_for = provider;
                self.push_log(note.clone());
                Some(Ok(note))
            }
            Ok(Err(message)) => {
                self.model_note =
                    "Could not read the server's list — check the address, or type the model name."
                        .into();
                self.push_log(message.clone());
                Some(Err(message))
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                self.model_pending = Some(rx);
                None
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                let message = "The model-list request ended without an answer.".to_string();
                self.model_note =
                    "Could not read the server's list — check the address, or type the model name."
                        .into();
                self.push_log(message.clone());
                Some(Err(message))
            }
        }
    }

    fn chat_prompt(&self, prompt: &str) -> String {
        format!(
            "You are a web designer building a small business website. Create a complete static website for: {prompt}.\n\
             Reply with exactly these sections separated by lines that read ===FILE: name=== where name is one of index.html, about.html, contact.html, styles.css.\n\
             Use semantic HTML5, link the stylesheet as styles.css, no external resources, no JavaScript.\n\
             Output only the ===FILE: sections and their contents."
        )
    }

    /// Fire off a generation into `dest`. Offline resolves immediately via the
    /// bundled demo generator; online providers run on a background thread.
    pub fn build(&mut self, dest: &Path) -> Option<Vec<(String, String)>> {
        let prompt = self.prompt.trim().to_string();
        if prompt.is_empty() {
            self.status = "Describe the website first.".into();
            self.status_kind = 3;
            return None;
        }
        self.pending_dir = Some(dest.to_path_buf());
        self.take_snapshot(dest);
        self.started = Some(std::time::Instant::now());
        match self.provider {
            0 => {
                self.status = "Building with the offline demo generator…".into();
                self.status_kind = 2;
                self.push_log("Offline demo: generating a four-page starter site.");
                Some(offline_site(&prompt))
            }
            1 => {
                let host = self.ollama_host.trim_end_matches('/').to_string();
                let model = self.ollama_model.clone();
                let chat = self.chat_prompt(&prompt);
                let wait = wait_words(self.timeout_secs);
                self.push_log(format!(
                    "POST {host}/api/chat · model {model} · streaming · waits up to {wait} of silence"
                ));
                let request = StreamRequest {
                    provider: 1,
                    base: host,
                    model,
                    key: String::new(),
                    messages: vec![serde_json::json!({ "role": "user", "content": chat })],
                    think: self.think,
                    timeout: Duration::from_secs(self.timeout_secs),
                };
                self.begin_stream(request);
                self.status = format!(
                    "Asking the local model… (waits up to {wait} of silence; the window stays usable)"
                );
                self.status_kind = 2;
                None
            }
            _ => {
                let base = self.remote_base.trim_end_matches('/').to_string();
                let model = self.remote_model.clone();
                let key = self.remote_key.clone();
                let chat = self.chat_prompt(&prompt);
                let wait = wait_words(self.timeout_secs);
                self.push_log(format!(
                    "POST {base}/chat/completions · model {model} · streaming · waits up to {wait} of silence"
                ));
                let request = StreamRequest {
                    provider: 2,
                    base,
                    model,
                    key,
                    messages: vec![serde_json::json!({ "role": "user", "content": chat })],
                    think: false,
                    timeout: Duration::from_secs(self.timeout_secs),
                };
                self.begin_stream(request);
                self.status = format!(
                    "Asking the remote model… (waits up to {wait} of silence; the window stays usable)"
                );
                self.status_kind = 2;
                None
            }
        }
    }

    /// Start a streamed request and reset the live read-out.
    fn begin_stream(&mut self, request: StreamRequest) {
        self.live_think.clear();
        self.live_text.clear();
        self.live_phase = 0;
        self.pending = Some(stream::start(request));
    }

    /// Ask the server two questions at once: is it reachable, and is the
    /// chosen model among the ones it has pulled? The answer is a status
    /// colour and a plain-English sentence.
    pub fn test_connection(&mut self) -> Option<Receiver<Result<(u8, String), String>>> {
        let (tx, rx) = std::sync::mpsc::channel();
        match self.provider {
            1 => {
                let host = self.ollama_host.trim_end_matches('/').to_string();
                let model = self.ollama_model.clone();
                self.push_log(format!(
                    "GET {host}/api/tags · checking the server and whether `{model}` is pulled"
                ));
                std::thread::spawn(move || {
                    let out = (|| -> Result<(u8, String), String> {
                        let agent = ureq::AgentBuilder::new()
                            .timeout_connect(Duration::from_secs(20))
                            .timeout_read(Duration::from_secs(30))
                            .build();
                        let answer = agent
                            .get(&format!("{host}/api/tags"))
                            .call()
                            .map_err(|e| reach_help(&e, &host))?;
                        let body = answer.into_string().map_err(|e| {
                            format!(
                                "The server answered, but its model list could not be read ({e})."
                            )
                        })?;
                        let names = parse_models(1, &body)?;
                        if AiState::model_is_listed(&model, &names) {
                            Ok((
                                1,
                                format!(
                                    "{host} answered. `{model}` is pulled and ready. {} model{} on the server: {}.",
                                    names.len(),
                                    if names.len() == 1 { "" } else { "s" },
                                    preview_models(&names)
                                ),
                            ))
                        } else {
                            Ok((
                                3,
                                format!(
                                    "{host} answered, but `{model}` is not among its pulled models. It has: {}. Pull the chosen one on the server with `ollama pull {model}`.",
                                    preview_models(&names)
                                ),
                            ))
                        }
                    })();
                    let _ = tx.send(out);
                });
            }
            2 => {
                let base = self.remote_base.trim_end_matches('/').to_string();
                let model = self.remote_model.clone();
                let key = self.remote_key.clone();
                self.push_log(format!(
                    "GET {base}/models · checking the server and whether `{model}` is listed"
                ));
                std::thread::spawn(move || {
                    let out = (|| -> Result<(u8, String), String> {
                        let agent = ureq::AgentBuilder::new()
                            .timeout_connect(Duration::from_secs(20))
                            .timeout_read(Duration::from_secs(30))
                            .build();
                        let mut request = agent
                            .get(&format!("{base}/models"))
                            .set("Content-Type", "application/json");
                        if !key.trim().is_empty() {
                            request =
                                request.set("Authorization", &format!("Bearer {}", key.trim()));
                        }
                        let answer = request.call().map_err(|e| reach_help(&e, &base))?;
                        let body = answer.into_string().map_err(|e| {
                            format!("The API answered, but its model list could not be read ({e}).")
                        })?;
                        let names = parse_models(2, &body)?;
                        if AiState::model_is_listed(&model, &names) {
                            Ok((
                                1,
                                format!(
                                    "{base} answered. `{model}` is listed and ready. {} model{} available: {}.",
                                    names.len(),
                                    if names.len() == 1 { "" } else { "s" },
                                    preview_models(&names)
                                ),
                            ))
                        } else {
                            Ok((
                                3,
                                format!(
                                    "{base} answered, but `{model}` is not in its model list. It offers: {}.",
                                    preview_models(&names)
                                ),
                            ))
                        }
                    })();
                    let _ = tx.send(out);
                });
            }
            _ => {
                let _ = tx.send(Ok((0, "Offline demo needs no connection.".to_string())));
            }
        }
        self.status = "Checking the server… (this can take up to 20 seconds)".into();
        self.status_kind = 2;
        Some(rx)
    }

    /// Read the four files the AI writes, remember anything they would
    /// overwrite so one click restores it.
    fn take_snapshot(&mut self, root: &Path) {
        self.snapshot.clear();
        for name in ["index.html", "about.html", "contact.html", "styles.css"] {
            let path = root.join(name);
            let bytes = std::fs::read(&path).ok();
            self.snapshot.push((path, bytes));
        }
        self.snapshot_label = "pre-AI snapshot".into();
    }

    /// Write the AI's files into the workspace and return the list written.
    pub fn apply_files(&mut self, root: &Path, files: &[(String, String)]) -> Vec<String> {
        let mut written = Vec::new();
        for (name, content) in files {
            let name = name.trim();
            if name.is_empty() || name.contains("..") || name.contains('/') {
                continue;
            }
            if std::fs::write(root.join(name), content).is_ok() {
                written.push(name.to_string());
            }
        }
        written
    }

    pub fn restore_snapshot(&mut self) -> usize {
        let mut restored = 0;
        for (path, bytes) in &self.snapshot {
            match bytes {
                Some(content) => {
                    if std::fs::write(path, content).is_ok() {
                        restored += 1;
                    }
                }
                None => {
                    let _ = std::fs::remove_file(path);
                    restored += 1;
                }
            }
        }
        self.snapshot.clear();
        restored
    }

    /// Split a model reply into (filename, contents) pairs.
    pub fn parse_files(text: &str) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        let mut current: Option<(String, String)> = None;
        for line in text.lines() {
            let trimmed = line.trim();
            if let Some(name) = trimmed.strip_prefix("===FILE:") {
                if let Some(done) = current.take() {
                    out.push(done);
                }
                let name = name.trim_end_matches('=').trim().to_string();
                current = Some((name, String::new()));
                continue;
            }
            if let Some((_, body)) = current.as_mut() {
                if !body.is_empty() {
                    body.push('\n');
                }
                body.push_str(line);
            }
        }
        if let Some(done) = current.take() {
            out.push(done);
        }
        if out.is_empty() {
            out.push(("index.html".to_string(), text.to_string()));
        }
        out
    }
}

/// First handful of model names, for the one-line server report.
fn preview_models(names: &[String]) -> String {
    if names.is_empty() {
        return "none".into();
    }
    let mut out = names
        .iter()
        .take(6)
        .map(|name| name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    if names.len() > 6 {
        out.push_str(&format!(", +{} more", names.len() - 6));
    }
    out
}

/// Turn a connection error into a sentence that says what to check.
fn reach_help(err: &ureq::Error, base: &str) -> String {
    match err {
        ureq::Error::Status(code, _) => format!(
            "{base} answered with HTTP {code}, so the server is reachable but refused to list its models."
        ),
        ureq::Error::Transport(transport) => {
            let detail = transport.to_string();
            let lower = detail.to_lowercase();
            let timed_out =
                lower.contains("timed out") || lower.contains("timeout") || lower.contains("10060");
            if timed_out {
                format!(
                    "No answer from {base} within 20 s ({detail}). The computer running the server may be off, asleep, or on a network this machine cannot reach."
                )
            } else {
                format!(
                    "Could not reach {base} ({detail}). Check the address and that the server is running."
                )
            }
        }
    }
}

// ---------------------------------------------------------------- offline demo

struct Palette {
    bg: &'static str,
    ink: &'static str,
    accent: &'static str,
    soft: &'static str,
}

const PALETTES: [Palette; 4] = [
    Palette {
        bg: "#f6f3ec",
        ink: "#2b2b26",
        accent: "#b5573a",
        soft: "#e9e4d8",
    },
    Palette {
        bg: "#101418",
        ink: "#e8e6df",
        accent: "#d8a24a",
        soft: "#1d232b",
    },
    Palette {
        bg: "#f2f6f4",
        ink: "#22332c",
        accent: "#3d7a5c",
        soft: "#e0eae5",
    },
    Palette {
        bg: "#fbf7fb",
        ink: "#35273d",
        accent: "#7a4a8c",
        soft: "#efe6f2",
    },
];

fn hash_prompt(prompt: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in prompt.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

fn title_from_prompt(prompt: &str) -> String {
    let words: Vec<&str> = prompt
        .split_whitespace()
        .filter(|w| w.len() > 2)
        .take(6)
        .collect();
    if words.is_empty() {
        return "My Website".into();
    }
    let mut t = words.join(" ");
    t.truncate(48);
    let mut chars = t.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => "My Website".into(),
    }
}

/// A complete, attractive starter site generated from the prompt alone —
/// the same role as the website's offline demo generator.
pub fn offline_site(prompt: &str) -> Vec<(String, String)> {
    let h = hash_prompt(prompt);
    let palette = &PALETTES[(h % PALETTES.len() as u64) as usize];
    let title = title_from_prompt(prompt);
    let tagline = format!("Welcome to {title} — everything you asked for, in one calm place.");
    let css = format!(
        ":root {{ --bg:{bg}; --ink:{ink}; --accent:{accent}; --soft:{soft}; }}\n\
         * {{ box-sizing: border-box; }}\n\
         body {{ margin:0; background:var(--bg); color:var(--ink); font-family:Georgia,'Times New Roman',serif; line-height:1.6; }}\n\
         header.site {{ display:flex; align-items:center; justify-content:space-between; padding:18px 48px; border-bottom:1px solid var(--soft); }}\n\
         .wordmark {{ font-size:20px; font-weight:bold; letter-spacing:.04em; text-decoration:none; color:var(--ink); }}\n\
         nav a {{ margin-left:22px; color:var(--ink); text-decoration:none; border-bottom:2px solid transparent; padding-bottom:2px; }}\n\
         nav a:hover {{ border-color:var(--accent); color:var(--accent); }}\n\
         .hero {{ padding:96px 48px 72px; max-width:980px; }}\n\
         .hero h1 {{ font-size:56px; line-height:1.08; margin:0 0 18px; }}\n\
         .hero p {{ font-size:19px; max-width:560px; color:inherit; opacity:.85; }}\n\
         .btn {{ display:inline-block; margin-top:26px; padding:12px 26px; background:var(--accent); color:#fff; text-decoration:none; border-radius:6px; font-family:Arial,sans-serif; font-size:14px; letter-spacing:.03em; }}\n\
         .cards {{ display:grid; grid-template-columns:repeat(3,1fr); gap:18px; padding:0 48px 72px; }}\n\
         .card {{ background:var(--soft); border-radius:10px; padding:22px; }}\n\
         .card h2 {{ font-size:19px; margin:0 0 8px; }}\n\
         footer {{ border-top:1px solid var(--soft); padding:18px 48px; font-size:13px; opacity:.75; }}\n\
         @media (max-width:720px) {{ .cards {{ grid-template-columns:1fr; }} .hero h1 {{ font-size:38px; }} header.site {{ padding:14px 20px; }} .hero, .cards, footer {{ padding-left:20px; padding-right:20px; }} }}\n",
        bg = palette.bg,
        ink = palette.ink,
        accent = palette.accent,
        soft = palette.soft
    );
    let nav = |current: &str| {
        ["index.html", "about.html", "contact.html"]
            .iter()
            .map(|f| {
                let label = f.trim_end_matches(".html");
                let label = label[..1].to_uppercase() + &label[1..];
                if *f == current {
                    format!("<a href=\"{f}\" aria-current=\"page\">{label}</a>\n    ")
                } else {
                    format!("<a href=\"{f}\">{label}</a>\n    ")
                }
            })
            .collect::<String>()
    };
    let page = |current: &str, body: String| {
        format!(
            "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n  <meta charset=\"utf-8\">\n  <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n  <title>{title}</title>\n  <link rel=\"stylesheet\" href=\"styles.css\">\n</head>\n<body>\n<header class=\"site\">\n  <a class=\"wordmark\" href=\"index.html\">{title}</a>\n  <nav>\n    {nav}\n  </nav>\n</header>\n{body}\n<footer>© {title}. Made with WebCraft.</footer>\n</body>\n</html>\n",
            nav = nav(current)
        )
    };
    let index_body = format!(
        "<section class=\"hero\">\n  <h1>{title}</h1>\n  <p>{tagline}</p>\n  <a class=\"btn\" href=\"contact.html\">Get in touch</a>\n</section>\n<section class=\"cards\">\n  <div class=\"card\"><h2>Crafted with care</h2><p>Every detail is considered, from the first sketch to the final pixel.</p></div>\n  <div class=\"card\"><h2>Made to last</h2><p>Thoughtful materials and honest work, built for the long haul.</p></div>\n  <div class=\"card\"><h2>Here for you</h2><p>Questions, custom work or just to say hello — we would love to hear from you.</p></div>\n</section>"
    );
    let about_body = format!(
        "<section class=\"hero\">\n  <h1>About {title}</h1>\n  <p>{title} started with a simple idea: do a few things, beautifully, and stand behind them completely.</p>\n  <a class=\"btn\" href=\"contact.html\">Say hello</a>\n</section>"
    );
    let contact_body = format!(
        "<section class=\"hero\">\n  <h1>Contact</h1>\n  <p>Write to us at <a href=\"mailto:hello@example.com\">hello@example.com</a> or call (555) 013-4499. We read everything and reply within one working day.</p>\n  <a class=\"btn\" href=\"index.html\">Back home</a>\n</section>"
    );
    vec![
        ("index.html".to_string(), page("index.html", index_body)),
        ("about.html".to_string(), page("about.html", about_body)),
        (
            "contact.html".to_string(),
            page("contact.html", contact_body),
        ),
        ("styles.css".to_string(), css),
    ]
}

/// Read the model names out of a server reply. Ollama puts them under
/// `models[].name`; an OpenAI-compatible API puts them under `data[].id`.
pub fn parse_models(provider: u8, body: &str) -> Result<Vec<String>, String> {
    let value: serde_json::Value = serde_json::from_str(body)
        .map_err(|e| format!("The server's answer was not valid JSON: {e}"))?;
    let mut names: Vec<String> = Vec::new();
    let list = if provider == 2 {
        value.get("data").and_then(|v| v.as_array())
    } else {
        value.get("models").and_then(|v| v.as_array())
    };
    if let Some(list) = list {
        for item in list {
            let name = if provider == 2 {
                item.get("id").and_then(|v| v.as_str())
            } else {
                item.get("name")
                    .and_then(|v| v.as_str())
                    .or_else(|| item.get("model").and_then(|v| v.as_str()))
            };
            if let Some(name) = name {
                let name = name.trim();
                if !name.is_empty() {
                    names.push(name.to_string());
                }
            }
        }
    }
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup();
    if names.is_empty() {
        return Err("The server answered, but offered no models. Pull or add one first.".into());
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::{AiSettings, AiState, parse_models};

    #[test]
    fn old_settings_get_the_long_wait_and_thinking() {
        let old: AiSettings = serde_json::from_str(r#"{"provider":1,"ollama_host":"http://x"}"#)
            .expect("old settings");
        assert_eq!(old.timeout_secs, 30 * 60);
        assert!(old.think);

        let chosen: AiSettings =
            serde_json::from_str(r#"{"provider":1,"timeout_secs":7200,"think":false}"#)
                .expect("new settings");
        assert_eq!(chosen.timeout_secs, 7200);
        assert!(!chosen.think);
    }

    #[test]
    fn chosen_model_matches_latest_variant() {
        let names = vec!["qwen4-35b-32k:latest".to_string(), "llama3:8b".to_string()];
        assert!(AiState::model_is_listed("qwen4-35b-32k:latest", &names));
        assert!(AiState::model_is_listed("qwen4-35b-32k", &names));
        assert!(!AiState::model_is_listed("qwen4-70b", &names));
        assert!(!AiState::model_is_listed("", &names));
    }

    #[test]
    fn ollama_tags_become_names() {
        let body = r#"{"models":[
            {"name":"qwen3:8b","model":"qwen3:8b","size":123},
            {"name":"llama3.2:latest","model":"llama3.2:latest","size":456}
        ]}"#;
        let models = parse_models(1, body).expect("models");
        assert_eq!(models, vec!["llama3.2:latest", "qwen3:8b"]);
    }

    #[test]
    fn openai_models_use_ids() {
        let body = r#"{"object":"list","data":[
            {"id":"gpt-4o-mini","object":"model"},
            {"id":"text-embedding-3-small","object":"model"}
        ]}"#;
        let models = parse_models(2, body).expect("models");
        assert_eq!(models, vec!["gpt-4o-mini", "text-embedding-3-small"]);
    }

    #[test]
    fn duplicates_and_empty_lists_are_handled() {
        let body = r#"{"models":[{"name":"a"},{"name":"a"},{"name":"b"}]}"#;
        assert_eq!(parse_models(1, body).unwrap(), vec!["a", "b"]);
        assert!(parse_models(1, r#"{"models":[]}"#).is_err());
        assert!(parse_models(2, "not json").is_err());
    }

    #[test]
    fn the_save_folder_falls_back_to_the_open_site() {
        use std::path::Path;
        let root = Path::new("C:/sites/open-site");
        let mut ai = AiState::default();
        assert_eq!(ai.resolve_dir(root), root);
        ai.save_dir = "C:/sites/new-site".into();
        assert_eq!(ai.resolve_dir(root), Path::new("C:/sites/new-site"));
        ai.save_dir = "nested".into();
        assert_eq!(ai.resolve_dir(root), root.join("nested"));
        ai.save_dir = "  ".into();
        assert_eq!(ai.resolve_dir(root), root);
    }

    #[test]
    fn the_chosen_folder_receives_the_generated_files() {
        use std::time::{SystemTime, UNIX_EPOCH};
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("webcraft-ai-save-{stamp}"));
        std::fs::create_dir_all(&dir).expect("temp folder");
        let mut ai = AiState::default();
        let files = super::offline_site("a neighbourhood coffee roastery");
        let written = ai.apply_files(&dir, &files);
        assert_eq!(written.len(), 4);
        for name in ["index.html", "about.html", "contact.html", "styles.css"] {
            assert!(dir.join(name).is_file(), "{name} missing");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_chosen_folder_and_last_build_are_remembered() {
        use std::time::{SystemTime, UNIX_EPOCH};
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let config = std::env::temp_dir().join(format!("webcraft-ai-config-{stamp}"));
        let mut ai = AiState::default();
        ai.save_dir = "C:/sites/my-new-site".into();
        ai.last_saved = Some(std::path::PathBuf::from("C:/sites/my-new-site"));
        ai.save(&config);
        let loaded = AiState::load(&config);
        assert_eq!(loaded.save_dir, "C:/sites/my-new-site");
        assert_eq!(
            loaded.last_saved.as_deref(),
            Some(std::path::Path::new("C:/sites/my-new-site"))
        );
        let _ = std::fs::remove_dir_all(&config);
    }
}
