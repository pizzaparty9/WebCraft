//! The AI Assistant: connects to a local Ollama server or any remote
//! OpenAI-compatible endpoint and generates a complete small website into the
//! current workspace. Like the test website it ships an offline demo
//! generator so it works with no keys, no network and no account, plus a
//! pre-build snapshot so one click restores the files it touched.

use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AiProvider {
    Offline = 0,
    Ollama = 1,
    Remote = 2,
}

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
    pub pending: Option<Receiver<Result<String, String>>>,
    pub snapshot: Vec<(PathBuf, Option<Vec<u8>>)>,
    pub snapshot_label: String,
    /// Short, non-blocking activity lines shown under the status message.
    pub log: Vec<String>,
    /// When the in-flight request started, for the elapsed-time read-out.
    pub started: Option<std::time::Instant>,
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
            ollama_model: "qwen3.5-9b-32k:latest".into(),
            remote_base: "https://api.openai.com/v1".into(),
            remote_model: "gpt-4o-mini".into(),
            remote_key: String::new(),
            prompt: String::new(),
            status: "Offline demo is selected — no keys or network needed.".into(),
            status_kind: 0,
            pending: None,
            snapshot: Vec::new(),
            snapshot_label: String::new(),
            log: Vec::new(),
            started: None,
        }
    }
}

fn settings_file(config_dir: &Path) -> PathBuf {
    config_dir.join("webcraft-ai.json")
}

#[derive(serde::Serialize, serde::Deserialize, Default)]
struct AiSettings {
    provider: u8,
    ollama_host: String,
    ollama_model: String,
    remote_base: String,
    remote_model: String,
    remote_key: String,
}

impl AiState {
    pub fn load(config_dir: &Path) -> Self {
        let mut ai = Self::default();
        if let Ok(text) = std::fs::read_to_string(settings_file(config_dir)) {
            if let Ok(s) = serde_json::from_str::<AiSettings>(&text) {
                ai.provider = s.provider.min(2);
                if !s.ollama_host.is_empty() { ai.ollama_host = s.ollama_host; }
                if !s.ollama_model.is_empty() { ai.ollama_model = s.ollama_model; }
                if !s.remote_base.is_empty() { ai.remote_base = s.remote_base; }
                if !s.remote_model.is_empty() { ai.remote_model = s.remote_model; }
                ai.remote_key = s.remote_key;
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

    fn chat_prompt(&self, prompt: &str) -> String {
        format!(
            "You are a web designer building a small business website. Create a complete static website for: {prompt}.\n\
             Reply with exactly these sections separated by lines that read ===FILE: name=== where name is one of index.html, about.html, contact.html, styles.css.\n\
             Use semantic HTML5, link the stylesheet as styles.css, no external resources, no JavaScript.\n\
             Output only the ===FILE: sections and their contents."
        )
    }

    /// Fire off a generation. Offline resolves immediately via the bundled
    /// demo generator; online providers run on a background thread.
    pub fn build(&mut self, root: &Path) -> Option<Vec<(String, String)>> {
        let prompt = self.prompt.trim().to_string();
        if prompt.is_empty() {
            self.status = "Describe the website first.".into();
            self.status_kind = 3;
            return None;
        }
        self.take_snapshot(root);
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
                self.push_log(format!("POST {host}/api/chat · model {model} · timeout 300 s"));
                let (tx, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    let out = (|| -> Result<String, String> {
                        let mut resp = ureq::post(&format!("{host}/api/chat"))
                            // A 32k-context pre-fill on a busy local box can take
                            // minutes; the old 60 s limit dropped the socket with
                            // os error 10060. The request now has five minutes and
                            // runs on this background thread, never on the UI one.
                            .timeout(std::time::Duration::from_secs(300))
                            .send_json(serde_json::json!({
                                "model": model,
                                "stream": false,
                                "messages": [{ "role": "user", "content": chat }],
                            }))
                            .map_err(|e| format!("Ollama did not answer within 300 s ({e}). Is {host} reachable and is `{model}` pulled?"))?;
                        let v: serde_json::Value = resp
                            .into_json()
                            .map_err(|e| format!("Could not read Ollama's reply: {e}"))?;
                        v.get("message")
                            .and_then(|m| m.get("content"))
                            .and_then(|c| c.as_str())
                            .map(str::to_string)
                            .ok_or_else(|| "Ollama's reply had no message content.".to_string())
                    })();
                    let _ = tx.send(out);
                });
                self.pending = Some(rx);
                self.status = "Asking the local model… (up to 5 minutes, the window stays usable)".into();
                self.status_kind = 2;
                None
            }
            _ => {
                let base = self.remote_base.trim_end_matches('/').to_string();
                let model = self.remote_model.clone();
                let key = self.remote_key.clone();
                let chat = self.chat_prompt(&prompt);
                self.push_log(format!("POST {base}/chat/completions · model {model} · timeout 300 s"));
                let (tx, rx) = std::sync::mpsc::channel();
                std::thread::spawn(move || {
                    let out = (|| -> Result<String, String> {
                        let mut req = ureq::post(&format!("{base}/chat/completions"))
                            .timeout(std::time::Duration::from_secs(300))
                            .set("Content-Type", "application/json");
                        if !key.trim().is_empty() {
                            req = req.set("Authorization", &format!("Bearer {}", key.trim()));
                        }
                        let mut resp = req
                            .send_json(serde_json::json!({
                                "model": model,
                                "temperature": 0.7,
                                "messages": [{ "role": "user", "content": chat }],
                            }))
                            .map_err(|e| format!("The API did not answer within 300 s ({e})."))?;
                        let v: serde_json::Value = resp
                            .into_json()
                            .map_err(|e| format!("Could not read the API reply: {e}"))?;
                        v.get("choices")
                            .and_then(|c| c.get(0))
                            .and_then(|c| c.get("message"))
                            .and_then(|m| m.get("content"))
                            .and_then(|c| c.as_str())
                            .map(str::to_string)
                            .ok_or_else(|| "The API reply had no message content.".to_string())
                    })();
                    let _ = tx.send(out);
                });
                self.pending = Some(rx);
                self.status = "Asking the remote model… (up to 5 minutes, the window stays usable)".into();
                self.status_kind = 2;
                None
            }
        }
    }

    pub fn test_connection(&mut self) -> Option<Receiver<Result<String, String>>> {
        let (tx, rx) = std::sync::mpsc::channel();
        match self.provider {
            1 => {
                let host = self.ollama_host.trim_end_matches('/').to_string();
                self.push_log(format!("GET {host}/api/tags"));
                std::thread::spawn(move || {
                    let out = ureq::get(&format!("{host}/api/tags"))
                        .timeout(std::time::Duration::from_secs(30))
                        .call()
                        .map(|_| "Ollama answered. Pull one with: ollama pull qwen3.5-9b-32k:latest".to_string())
                        .map_err(|e| format!("Ollama unreachable at {host} ({e}). Check the address and that the server is running."));
                    let _ = tx.send(out);
                });
            }
            2 => {
                let base = self.remote_base.trim_end_matches('/').to_string();
                let key = self.remote_key.clone();
                self.push_log(format!("GET {base}/models"));
                std::thread::spawn(move || {
                    let mut req = ureq::get(&format!("{base}/models"))
                        .timeout(std::time::Duration::from_secs(30))
                        .set("Content-Type", "application/json");
                    if !key.trim().is_empty() {
                        req = req.set("Authorization", &format!("Bearer {}", key.trim()));
                    }
                    let out = req
                        .call()
                        .map(|_| "The API answered — connection good.".to_string())
                        .map_err(|e| format!("The API did not answer: {e}"));
                    let _ = tx.send(out);
                });
            }
            _ => {
                let _ = tx.send(Ok("Offline demo needs no connection.".to_string()));
            }
        }
        self.status = "Testing the connection…".into();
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
    pub fn apply_files(
        &mut self,
        root: &Path,
        files: &[(String, String)],
    ) -> Vec<String> {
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

// ---------------------------------------------------------------- offline demo

struct Palette {
    bg: &'static str,
    ink: &'static str,
    accent: &'static str,
    soft: &'static str,
}

const PALETTES: [Palette; 4] = [
    Palette { bg: "#f6f3ec", ink: "#2b2b26", accent: "#b5573a", soft: "#e9e4d8" },
    Palette { bg: "#101418", ink: "#e8e6df", accent: "#d8a24a", soft: "#1d232b" },
    Palette { bg: "#f2f6f4", ink: "#22332c", accent: "#3d7a5c", soft: "#e0eae5" },
    Palette { bg: "#fbf7fb", ink: "#35273d", accent: "#7a4a8c", soft: "#efe6f2" },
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
    let tagline = format!(
        "Welcome to {title} — everything you asked for, in one calm place."
    );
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
        ("contact.html".to_string(), page("contact.html", contact_body)),
        ("styles.css".to_string(), css),
    ]
}
