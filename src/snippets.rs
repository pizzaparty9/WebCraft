//! User snippets: the blocks the person saves from a selection, shown in the
//! Snippets panel and kept between runs (reference picture 122's Snippet
//! dialog). A snippet either wraps the selected code (`wrap`) or inserts its
//! before/after text as one block.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Snippet {
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// Trigger + Tab expands the snippet in Dreamweaver; kept so the field is
    /// not lost, and shown in the panel.
    #[serde(default)]
    pub trigger: String,
    #[serde(default)]
    pub wrap: bool,
    #[serde(default)]
    pub before: String,
    #[serde(default)]
    pub after: String,
}

impl Snippet {
    pub fn summary(&self) -> String {
        let text = if self.before.trim().is_empty() {
            self.after.trim()
        } else {
            self.before.trim()
        };
        let one_line = text.lines().next().unwrap_or("").trim();
        if self.wrap {
            format!("Wrap · {one_line}")
        } else {
            format!("Block · {one_line}")
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SnippetStore {
    #[serde(default)]
    pub items: Vec<Snippet>,
}

fn store_file(config_dir: &Path) -> PathBuf {
    config_dir.join("webcraft-snippets.json")
}

impl SnippetStore {
    pub fn load(config_dir: &Path) -> Self {
        std::fs::read_to_string(store_file(config_dir))
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, config_dir: &Path) {
        let _ = std::fs::create_dir_all(config_dir);
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(store_file(config_dir), text);
        }
    }

    /// Add a new snippet, or replace the one at `index` when editing.
    pub fn put(&mut self, index: Option<usize>, snippet: Snippet) {
        match index {
            Some(i) if i < self.items.len() => self.items[i] = snippet,
            _ => self.items.push(snippet),
        }
    }

    pub fn remove(&mut self, index: usize) -> Option<Snippet> {
        if index < self.items.len() {
            Some(self.items.remove(index))
        } else {
            None
        }
    }

    pub fn find_trigger(&self, trigger: &str) -> Option<&Snippet> {
        let trigger = trigger.trim();
        if trigger.is_empty() {
            return None;
        }
        self.items
            .iter()
            .find(|s| s.trigger.trim().eq_ignore_ascii_case(trigger))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!("webcraft-snippets-{tag}-{stamp}"))
    }

    #[test]
    fn snippets_survive_a_save_and_load() {
        let dir = temp_dir("roundtrip");
        let mut store = SnippetStore::default();
        store.put(
            None,
            Snippet {
                name: "Callout".into(),
                description: "A tinted box".into(),
                trigger: "callout".into(),
                wrap: false,
                before: "<aside class=\"callout\">".into(),
                after: "</aside>".into(),
            },
        );
        store.save(&dir);
        let loaded = SnippetStore::load(&dir);
        assert_eq!(loaded.items.len(), 1);
        assert_eq!(loaded.items[0].name, "Callout");
        assert!(loaded.find_trigger("CALLOUT").is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn put_replaces_a_known_index_or_appends() {
        let mut store = SnippetStore::default();
        let base = Snippet {
            name: "One".into(),
            ..Default::default()
        };
        store.put(None, base.clone());
        store.put(Some(0), Snippet { name: "Two".into(), ..base.clone() });
        assert_eq!(store.items.len(), 1);
        assert_eq!(store.items[0].name, "Two");
        store.put(Some(9), base);
        assert_eq!(store.items.len(), 2);
        assert_eq!(store.remove(1).map(|s| s.name), Some("One".into()));
        assert_eq!(store.items.len(), 1);
    }

    #[test]
    fn a_missing_or_broken_file_reads_as_empty() {
        let dir = temp_dir("broken");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(store_file(&dir), "{ not json").unwrap();
        assert!(SnippetStore::load(&dir).items.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
