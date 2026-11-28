//! Recently opened decks, persisted as JSON in the app config directory.
//!
//! The store owns its file, its ordering, and its size cap. Disk failures are
//! swallowed by design: recents are a convenience, never a blocker.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

/// Upper bound on remembered decks.
const MAX_ENTRIES: usize = 30;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecentEntry {
    pub path: String,
    pub title: String,
    pub size: u64,
    pub opened_at: u64,
    /// SHA-256 of the archive; names its cache directory.
    pub hash: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RecentView {
    pub path: String,
    pub title: String,
    pub size: u64,
    pub opened_at: u64,
    pub exists: bool,
}

/// The recents model: one file, most-recent-first, capped.
pub struct RecentStore {
    path: PathBuf,
    entries: Mutex<Vec<RecentEntry>>,
}

impl RecentStore {
    /// Load the store from `path`; a missing or corrupt file starts empty.
    pub fn load(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let entries = fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str::<Vec<RecentEntry>>(&raw).ok())
            .unwrap_or_default();
        Self {
            path,
            entries: Mutex::new(entries),
        }
    }

    /// The archive hash of every entry: exactly the decks whose cache
    /// directories survive a prune.
    pub fn hashes(&self) -> Vec<String> {
        self.entries
            .lock()
            .unwrap()
            .iter()
            .map(|entry| entry.hash.clone())
            .collect()
    }

    /// The stored path of every entry.
    pub fn paths(&self) -> Vec<String> {
        self.entries
            .lock()
            .unwrap()
            .iter()
            .map(|entry| entry.path.clone())
            .collect()
    }

    /// All entries, most recent first, annotated with existence.
    pub fn views(&self) -> Vec<RecentView> {
        let entries = self.entries.lock().unwrap();
        let mut views: Vec<RecentView> = entries
            .iter()
            .map(|entry| RecentView {
                exists: Path::new(&entry.path).is_file(),
                path: entry.path.clone(),
                title: entry.title.clone(),
                size: entry.size,
                opened_at: entry.opened_at,
            })
            .collect();
        views.sort_by_key(|view| std::cmp::Reverse(view.opened_at));
        views
    }

    /// Remember a deck at the front of the list.
    pub fn record(&self, path: String, title: &str, size: u64, hash: &str) {
        let opened_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_secs())
            .unwrap_or(0);
        let snapshot = {
            let mut entries = self.entries.lock().unwrap();
            entries.retain(|entry| entry.path != path);
            entries.insert(
                0,
                RecentEntry {
                    path,
                    title: title.to_string(),
                    size,
                    opened_at,
                    hash: hash.to_string(),
                },
            );
            entries.truncate(MAX_ENTRIES);
            entries.clone()
        };
        self.persist(&snapshot);
    }

    /// Forget one deck by its display path.
    pub fn remove(&self, path: &str) {
        let snapshot = {
            let mut entries = self.entries.lock().unwrap();
            entries.retain(|entry| entry.path != path);
            entries.clone()
        };
        self.persist(&snapshot);
    }

    /// Forget every deck whose file no longer exists. Returns how many
    /// entries were removed.
    pub fn remove_missing(&self) -> usize {
        let (snapshot, removed) = {
            let mut entries = self.entries.lock().unwrap();
            let before = entries.len();
            entries.retain(|entry| Path::new(&entry.path).is_file());
            (entries.clone(), before - entries.len())
        };
        self.persist(&snapshot);
        removed
    }

    /// Best-effort write; recents must never break the app.
    fn persist(&self, entries: &[RecentEntry]) {
        if let Some(parent) = self.path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(raw) = serde_json::to_vec_pretty(entries) {
            let _ = fs::write(&self.path, raw);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> RecentStore {
        RecentStore::load(PathBuf::new())
    }

    fn record(store: &RecentStore, path: &str, title: &str) {
        store.record(path.into(), title, 1, &format!("hash-{path}"));
    }

    #[test]
    fn record_fronts_and_dedupes() {
        let store = store();
        record(&store, "a", "A");
        record(&store, "b", "B");
        record(&store, "a", "A2");
        let views = store.views();
        assert_eq!(views.len(), 2);
        assert_eq!(views[0].path, "a");
        assert_eq!(views[0].title, "A2");
        assert_eq!(views[1].path, "b");
    }

    #[test]
    fn record_caps_at_thirty() {
        let store = store();
        for index in 0..40 {
            record(&store, &format!("deck-{index}"), "T");
        }
        assert_eq!(store.views().len(), MAX_ENTRIES);
        assert_eq!(store.views()[0].path, "deck-39");
        assert_eq!(store.views()[29].path, "deck-10");
    }

    #[test]
    fn remove_drops_only_the_matching_path() {
        let store = store();
        record(&store, "a", "A");
        record(&store, "b", "B");
        store.remove("a");
        let views = store.views();
        assert_eq!(views.len(), 1);
        assert_eq!(views[0].path, "b");
    }

    #[test]
    fn remove_missing_keeps_existing_files_only() {
        let temp = tempfile::tempdir().unwrap();
        let present = temp.path().join("here.slidevdeck");
        fs::write(&present, "deck").unwrap();
        let store = RecentStore::load(PathBuf::new());
        record(&store, &present.display().to_string(), "Present");
        record(&store, "gone-a", "Gone A");
        record(&store, "gone-b", "Gone B");

        let removed = store.remove_missing();
        assert_eq!(removed, 2);
        let views = store.views();
        assert_eq!(views.len(), 1);
        assert_eq!(views[0].title, "Present");
        assert!(views[0].exists);
    }

    #[test]
    fn load_round_trips_through_disk() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("recents.json");
        {
            let store = RecentStore::load(path.clone());
            store.record("x".into(), "X", 9, "hash-x");
        }
        let reloaded = RecentStore::load(path);
        let views = reloaded.views();
        assert_eq!(views.len(), 1);
        assert_eq!(views[0].path, "x");
        assert_eq!(views[0].size, 9);
        assert_eq!(reloaded.hashes(), vec!["hash-x"]);
    }

    #[test]
    fn hashes_follow_the_list() {
        let store = store();
        record(&store, "a", "A");
        record(&store, "b", "B");
        // Most recent first, like `views`.
        assert_eq!(store.hashes(), vec!["hash-b", "hash-a"]);
        store.remove("a");
        assert_eq!(store.hashes(), vec!["hash-b"]);
    }

    #[test]
    fn entries_without_a_hash_are_dropped() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("recents.json");
        // An entry without a hash names no cache directory, so the list
        // starts over rather than keeping a deck it cannot account for.
        fs::write(
            &path,
            r#"[{"path":"a","title":"A","size":1,"opened_at":1}]"#,
        )
        .unwrap();
        assert!(RecentStore::load(path).views().is_empty());
    }

    #[test]
    fn load_tolerates_corrupt_files() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("recents.json");
        fs::write(&path, "not json").unwrap();
        assert!(RecentStore::load(path).views().is_empty());
    }

    #[test]
    fn ephemeral_never_writes() {
        let store = RecentStore::load(PathBuf::new());
        store.record("a".into(), "A", 1, "hash-a");
        assert_eq!(store.views().len(), 1);
    }
}
