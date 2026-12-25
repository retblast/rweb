use crate::Result;
use serde::{Deserialize, Serialize};
use std::{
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

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct BrowserData {
    pub bookmarks: Vec<Bookmark>,
    pub history: Vec<HistoryEntry>,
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
        assert!(!data.toggle_bookmark("https://ladybird.org", "Ladybird"));
        assert!(!data.is_bookmarked("https://ladybird.org"));

        data.record_visit("rweb://newtab", "New Tab");
        assert!(data.history.is_empty());

        data.record_visit("https://ladybird.org", "Ladybird");
        data.record_visit("https://ladybird.org", "Ladybird Browser");
        assert_eq!(data.history.len(), 1);
        assert_eq!(data.history[0].title, "Ladybird Browser");
    }

    #[test]
    fn test_store_roundtrip_json() -> Result<()> {
        let dir = env::temp_dir().join(format!("rweb-store-test-{}", std::process::id()));
        let store = DataStore::new(dir.join("browser-data.json"));
        let mut data = BrowserData::default();
        data.toggle_bookmark("https://example.com", "Example");
        data.record_visit("https://example.com", "Example");
        store.save(&data)?;
        let loaded = store.load()?;
        assert_eq!(loaded.bookmarks.len(), 1);
        assert_eq!(loaded.history.len(), 1);
        let _ = fs::remove_dir_all(dir);
        Ok(())
    }
}
