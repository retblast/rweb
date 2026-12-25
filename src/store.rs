use crate::Result;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    env, fs, io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_HISTORY_ENTRIES: usize = 500;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bookmark {
    pub url: String,
    pub title: String,
    pub added_at: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub url: String,
    pub title: String,
    pub visited_at: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedTab {
    pub url: String,
    pub title: String,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionData {
    #[serde(default)]
    pub tabs: Vec<SavedTab>,

    #[serde(default)]
    pub active_tab: usize,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct BrowserData {
    #[serde(default)]
    pub bookmarks: Vec<Bookmark>,

    #[serde(default)]
    pub history: Vec<HistoryEntry>,

    #[serde(default)]
    pub zoom_by_host: BTreeMap<String, f64>,

    #[serde(default)]
    pub session: SessionData,

    #[serde(default)]
    pub show_bookmarks_bar: bool,
}

impl BrowserData {
    pub fn is_bookmarked(&self, url: &str) -> bool {
        self.bookmarks.iter().any(|b| b.url == url)
    }

    pub fn toggle_bookmark(&mut self, url: impl Into<String>, title: impl Into<String>) -> bool {
        let url = url.into();
        if let Some(index) = self.bookmarks.iter().position(|b| b.url == url) {
            self.bookmarks.remove(index);
            false
        } else {
            let title = title.into();
            let display_title = if title.is_empty() { url.clone() } else { title };
            self.bookmarks.insert(
                0,
                Bookmark {
                    url,
                    title: display_title,
                    added_at: now_unix(),
                },
            );
            true
        }
    }

    pub fn remove_bookmark(&mut self, url: &str) -> bool {
        if let Some(index) = self.bookmarks.iter().position(|b| b.url == url) {
            self.bookmarks.remove(index);
            true
        } else {
            false
        }
    }

    pub fn record_visit(&mut self, url: impl Into<String>, title: impl Into<String>) {
        let url = url.into();
        if url.is_empty() || url.starts_with("rweb://") || url == "about:blank" {
            return;
        }
        let title = title.into();
        let display_title = if title.is_empty() { url.clone() } else { title };
        if let Some(first) = self.history.first_mut()
            && first.url == url
        {
            first.title = display_title;
            first.visited_at = now_unix();
            return;
        }
        self.history.insert(
            0,
            HistoryEntry {
                url,
                title: display_title,
                visited_at: now_unix(),
            },
        );
        self.history.truncate(MAX_HISTORY_ENTRIES);
    }

    pub fn remove_history_entry(&mut self, url: &str, visited_at: u64) -> bool {
        if let Some(index) = self
            .history
            .iter()
            .position(|h| h.url == url && h.visited_at == visited_at)
        {
            self.history.remove(index);
            true
        } else {
            false
        }
    }

    pub fn clear_history(&mut self) {
        self.history.clear();
    }

    pub fn host_zoom(&self, url: &str) -> f64 {
        extract_host(url)
            .and_then(|host| self.zoom_by_host.get(host).copied())
            .unwrap_or(1.0)
    }

    pub fn set_host_zoom(&mut self, url: &str, zoom: f64) {
        let Some(host) = extract_host(url) else {
            return;
        };
        let clamped = zoom.clamp(0.5, 3.0);
        if (clamped - 1.0).abs() < 0.01 {
            self.zoom_by_host.remove(host);
        } else {
            self.zoom_by_host.insert(host.to_owned(), clamped);
        }
    }

    pub fn set_session(&mut self, tabs: Vec<SavedTab>, active_tab: usize) {
        let active = if tabs.is_empty() {
            0
        } else {
            active_tab.min(tabs.len() - 1)
        };
        self.session = SessionData {
            tabs,
            active_tab: active,
        };
    }
}

pub fn extract_host(url: &str) -> Option<&str> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let host_port = rest.split('/').next()?;
    let host = host_port.split(':').next()?;
    (!host.is_empty()).then_some(host)
}

pub struct DataStore {
    path: PathBuf,
}

impl DataStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn default_store() -> Option<Self> {
        let base = env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
        Some(Self::new(base.join("rweb").join("browser-data.json")))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn load(&self) -> Result<BrowserData> {
        match fs::read_to_string(&self.path) {
            Ok(text) => Ok(serde_json::from_str(&text)?),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(BrowserData::default()),
            Err(err) => Err(err.into()),
        }
    }

    pub fn save(&self, data: &BrowserData) -> Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp = self.path.with_extension("json.tmp");
        let bytes = serde_json::to_vec_pretty(data)?;
        fs::write(&tmp, bytes)?;
        fs::rename(tmp, &self.path)?;
        Ok(())
    }
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_store_toggle_bookmark_and_record_history() {
        let mut data = BrowserData::default();
        assert!(!data.is_bookmarked("https://ladybird.org"));
        assert!(data.toggle_bookmark("https://ladybird.org", "Ladybird"));
        assert!(data.is_bookmarked("https://ladybird.org"));
        assert!(data.remove_bookmark("https://ladybird.org"));
        assert!(!data.is_bookmarked("https://ladybird.org"));

        data.record_visit("rweb://newtab", "New Tab");
        assert!(data.history.is_empty());

        data.record_visit("https://ladybird.org", "Ladybird");
        data.record_visit("https://ladybird.org", "Ladybird Browser");
        assert_eq!(data.history.len(), 1);
        assert_eq!(data.history[0].title, "Ladybird Browser");
        let ts = data.history[0].visited_at;
        assert!(data.remove_history_entry("https://ladybird.org", ts));
        assert!(data.history.is_empty());
    }

    #[test]
    fn test_store_zoom_by_host_and_session() {
        let mut data = BrowserData::default();
        assert_eq!(
            extract_host("https://ladybird.org/about"),
            Some("ladybird.org")
        );
        assert_eq!(extract_host("http://localhost:8080/x"), Some("localhost"));
        assert_eq!(extract_host("rweb://newtab"), None);

        assert!((data.host_zoom("https://ladybird.org") - 1.0).abs() < f64::EPSILON);
        data.set_host_zoom("https://ladybird.org/docs", 1.2);
        assert!((data.host_zoom("https://ladybird.org/other") - 1.2).abs() < 0.001);
        data.set_host_zoom("https://ladybird.org", 1.0);
        assert!(data.zoom_by_host.is_empty());

        data.set_session(
            vec![SavedTab {
                url: "https://example.com".into(),
                title: "Example".into(),
            }],
            9,
        );
        assert_eq!(data.session.active_tab, 0);
    }

    #[test]
    fn test_store_roundtrip_json() -> Result<()> {
        let dir = env::temp_dir().join(format!("rweb-store-test-{}", std::process::id()));
        let store = DataStore::new(dir.join("browser-data.json"));
        let mut data = BrowserData::default();
        data.toggle_bookmark("https://example.com", "Example");
        data.record_visit("https://example.com", "Example");
        data.set_host_zoom("https://example.com", 1.3);
        data.show_bookmarks_bar = true;
        data.set_session(
            vec![SavedTab {
                url: "https://example.com".into(),
                title: "Example".into(),
            }],
            0,
        );
        store.save(&data)?;
        let loaded = store.load()?;
        assert_eq!(loaded.bookmarks.len(), 1);
        assert_eq!(loaded.history.len(), 1);
        assert!(loaded.show_bookmarks_bar);
        assert_eq!(loaded.session.tabs.len(), 1);
        assert!((loaded.host_zoom("https://example.com") - 1.3).abs() < 0.001);
        let _ = fs::remove_dir_all(dir);
        Ok(())
    }
}
