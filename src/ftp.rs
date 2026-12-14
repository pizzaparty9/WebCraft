//! Deploy tooling for the native workspace: saved server profiles and a
//! FileZilla-style transfer window. The connections are simulated exactly
//! like the test website (nothing leaves this computer); the local pane
//! lists the real files of the site being edited.

use std::collections::HashSet;
use std::path::PathBuf;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct ServerProfile {
    pub name: String,
    pub protocol: String,
    pub host: String,
    pub port: String,
    pub username: String,
    pub password: String,
    pub remote_path: String,
    pub web_url: String,
}

impl Default for ServerProfile {
    fn default() -> Self {
        Self {
            name: "Local preview".into(),
            protocol: "SFTP".into(),
            host: "localhost".into(),
            port: "22".into(),
            username: "webcraft".into(),
            password: String::new(),
            remote_path: "/public_html/webcraft".into(),
            web_url: "http://localhost/webcraft".into(),
        }
    }
}

#[derive(Clone)]
pub struct RemoteNode {
    pub name: String,
    pub dir: bool,
    pub size: u64,
    pub date: String,
    pub children: Vec<RemoteNode>,
}

impl RemoteNode {
    fn file(name: &str, size: u64) -> Self {
        Self {
            name: name.into(),
            dir: false,
            size,
            date: today(),
            children: Vec::new(),
        }
    }

    fn dir(name: &str, children: Vec<RemoteNode>) -> Self {
        Self {
            name: name.into(),
            dir: true,
            size: 0,
            date: today(),
            children,
        }
    }
}

fn today() -> String {
    // yyyy-mm-dd from the clock without a chrono dependency.
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    // Civil-from-days algorithm (Howard Hinnant).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

#[derive(Clone)]
pub struct Transfer {
    pub name: String,
    pub dir: &'static str,
    pub pct: u32,
}

pub struct FtpState {
    pub servers: Vec<ServerProfile>,
    pub connected: bool,
    pub connecting_until: Option<f64>,
    pub active_server: usize,
    pub remote_path: String,
    pub remote_tree: Option<Vec<RemoteNode>>,
    pub selected_local: HashSet<String>,
    pub selected_remote: HashSet<String>,
    pub queue: Vec<Transfer>,
    pub log: Vec<String>,
    pub status: String,
}

fn default_remote_tree() -> Vec<RemoteNode> {
    vec![RemoteNode::dir(
        "public_html",
        vec![
            RemoteNode::file("index.html", 4200),
            RemoteNode::file("styles.css", 3100),
            RemoteNode::dir("assets", vec![RemoteNode::file("logo.png", 18_200)]),
        ],
    )]
}

fn config_file(config_dir: &std::path::Path) -> PathBuf {
    config_dir.join("webcraft-servers.json")
}

impl FtpState {
    pub fn load(config_dir: &std::path::Path) -> Self {
        let servers = std::fs::read_to_string(config_file(config_dir))
            .ok()
            .and_then(|s| serde_json::from_str::<Vec<ServerProfile>>(&s).ok())
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| vec![ServerProfile::default()]);
        Self {
            servers,
            connected: false,
            connecting_until: None,
            active_server: 0,
            remote_path: "/".into(),
            remote_tree: None,
            selected_local: HashSet::new(),
            selected_remote: HashSet::new(),
            queue: Vec::new(),
            log: vec!["Ready.".into()],
            status: "Not connected.".into(),
        }
    }

    pub fn save_servers(&self, config_dir: &std::path::Path) {
        let _ = std::fs::create_dir_all(config_dir);
        if let Ok(text) = serde_json::to_string_pretty(&self.servers) {
            let _ = std::fs::write(config_file(config_dir), text);
        }
    }

    pub fn active(&self) -> &ServerProfile {
        self.servers
            .get(self.active_server)
            .unwrap_or(&self.servers[0])
    }

    pub fn active_mut(&mut self) -> &mut ServerProfile {
        let i = self.active_server.min(self.servers.len().saturating_sub(1));
        &mut self.servers[i]
    }

    pub fn log(&mut self, msg: impl Into<String>) {
        let stamp = {
            let secs = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs() % 86_400)
                .unwrap_or(0);
            format!(
                "{:02}:{:02}:{:02}",
                secs / 3600,
                (secs / 60) % 60,
                secs % 60
            )
        };
        self.log.insert(0, format!("[{stamp}] {}", msg.into()));
        self.log.truncate(40);
    }

    pub fn connect(&mut self, now: f64) {
        if self.connecting_until.is_some() || self.connected {
            return;
        }
        let host = self.active().host.trim().to_string();
        if host.is_empty() {
            self.status = "Enter a host first.".into();
            return;
        }
        self.connecting_until = Some(now + 0.9);
        self.status = format!("Connecting to {host}...");
        self.log(format!(
            "Connecting to {}://{}:{} as {}...",
            self.active().protocol.to_lowercase(),
            host,
            self.active().port,
            if self.active().username.trim().is_empty() {
                "anonymous".into()
            } else {
                self.active().username.clone()
            }
        ));
    }

    pub fn disconnect(&mut self) {
        self.connected = false;
        self.connecting_until = None;
        self.remote_tree = None;
        self.selected_remote.clear();
        self.status = "Not connected.".into();
        self.log("Disconnected.");
    }

    /// Advance the fake connection timer and any in-flight transfers.
    pub fn tick(&mut self, now: f64) {
        if let Some(until) = self.connecting_until {
            if now >= until {
                self.connecting_until = None;
                self.connected = true;
                let host = self.active().host.clone();
                self.remote_path = self.active().remote_path.clone();
                self.remote_tree = Some(default_remote_tree());
                self.status = format!("Connected to {host}");
                self.log(format!("Connected. Remote folder: {0}", self.remote_path));
            }
        }
        for t in &mut self.queue {
            if t.pct < 100 {
                t.pct = (t.pct + 5).min(100);
            }
        }
    }

    fn remote_root_children(&mut self) -> Option<&mut Vec<RemoteNode>> {
        self.remote_tree
            .as_mut()
            .and_then(|t| t.first_mut())
            .map(|n| &mut n.children)
    }

    pub fn upload_selected(&mut self) {
        if !self.connected {
            return;
        }
        let names: Vec<String> = self.selected_local.iter().cloned().collect();
        if names.is_empty() {
            self.log("Nothing selected locally.");
            return;
        }
        for n in &names {
            if !self.queue.iter().any(|q| q.name == *n && q.pct < 100) {
                self.queue.push(Transfer {
                    name: n.clone(),
                    dir: "upload",
                    pct: 0,
                });
            }
        }
        self.log(format!("Uploading {} file(s)...", names.len()));
        self.selected_local.clear();
    }

    pub fn download_selected(&mut self) {
        if !self.connected {
            return;
        }
        let paths: Vec<String> = self.selected_remote.iter().cloned().collect();
        if paths.is_empty() {
            self.log("Nothing selected remotely.");
            return;
        }
        for p in &paths {
            let name = p
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .unwrap_or(p)
                .to_string();
            self.queue.push(Transfer {
                name,
                dir: "download",
                pct: 0,
            });
        }
        self.log(format!("Downloading {} file(s)...", paths.len()));
        self.selected_remote.clear();
    }

    /// Files that finished an upload are mirrored into the remote root (shallow,
    /// matching the website's demo behaviour). `sizes` carries local file sizes so
    /// the mirrored entries show a realistic size.
    pub fn settle_uploads(&mut self, sizes: &std::collections::HashMap<String, u64>) {
        let done: Vec<String> = self
            .queue
            .iter()
            .filter(|t| t.pct >= 100 && t.dir == "upload")
            .map(|t| t.name.clone())
            .collect();
        for name in done {
            if let Some(children) = self.remote_root_children() {
                if !children.iter().any(|c| c.name == name) {
                    let size = sizes.get(&name).copied().unwrap_or(1);
                    children.push(RemoteNode::file(&name, size));
                    self.log(format!("Uploaded {name}"));
                }
            }
        }
    }

    pub fn delete_selected_remote(&mut self) {
        if !self.connected {
            return;
        }
        let paths: Vec<String> = self.selected_remote.drain().collect();
        if paths.is_empty() {
            self.log("Nothing selected remotely.");
            return;
        }
        for p in &paths {
            let name = p
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .unwrap_or(p)
                .to_string();
            if let Some(children) = self.remote_root_children() {
                children.retain(|c| c.name != name);
            }
            self.log(format!("Deleted {name}"));
        }
    }

    pub fn mkdir(&mut self, name: &str) {
        if !self.connected {
            return;
        }
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        if let Some(children) = self.remote_root_children() {
            children.push(RemoteNode::dir(name, Vec::new()));
        }
        self.log(format!("Created folder {name}"));
    }
}
