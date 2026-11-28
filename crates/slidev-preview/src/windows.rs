//! Deck window lifecycle.
//!
//! One webview window shows one deck in one mode. This module owns that
//! invariant: the label-to-site mapping the custom protocol serves from and
//! the label-to-(archive, mode) mapping the open/detach flows rely on are
//! only modified through [`Manager`].

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use crate::protocol::{self, Site};

/// How a window presents its deck.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Normal preview at the deck's base route.
    Deck,
    /// Presenter view at `<base>presenter/`.
    Presenter,
}

/// Window bookkeeping for one open webview.
struct Slot {
    archive: PathBuf,
    mode: Mode,
}

/// The deck-window model: every mutation of window state goes through here.
/// Constructed only through [`Manager::new`] so the injected registry is the
/// one the protocol serves from; a `Default` would own an orphan registry
/// and every window would 404.
pub struct Manager {
    registry: Arc<protocol::Registry>,
    slots: Mutex<HashMap<String, Slot>>,
    next_id: AtomicU64,
}

impl Manager {
    pub fn new(sites: Arc<protocol::Registry>) -> Self {
        Self {
            registry: sites,
            slots: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
        }
    }

    /// Label of the window already showing `archive` in `mode`.
    pub fn find(&self, archive: &PathBuf, mode: Mode) -> Option<String> {
        self.slots
            .lock()
            .unwrap()
            .iter()
            .find(|slot| slot.1.archive == *archive && slot.1.mode == mode)
            .map(|(label, _)| label.clone())
    }

    /// Drop a stale mapping whose window no longer exists.
    pub fn forget(&self, archive: &PathBuf, mode: Mode) {
        let stale: Vec<String> = {
            let mut slots = self.slots.lock().unwrap();
            let stale: Vec<String> = slots
                .iter()
                .filter(|(_, slot)| slot.archive == *archive && slot.mode == mode)
                .map(|(label, _)| label.clone())
                .collect();
            slots.retain(|label, _| !stale.contains(label));
            stale
        };
        for label in stale {
            self.registry.remove(&label);
        }
    }

    /// Make the site available to the protocol handler before the window
    /// starts loading, so its early requests resolve.
    pub fn mount(&self, label: &str, site: Site) {
        self.registry.insert(label, site);
    }

    /// Record the window's deck identity once creation succeeded.
    pub fn bind(&self, label: &str, archive: PathBuf, mode: Mode) {
        self.slots
            .lock()
            .unwrap()
            .insert(label.to_string(), Slot { archive, mode });
    }

    /// Remove a window entirely: its site and its slot.
    pub fn detach(&self, label: &str) {
        self.registry.remove(label);
        self.slots.lock().unwrap().remove(label);
    }

    /// The site registry windows are served from.
    pub fn registry(&self) -> Arc<protocol::Registry> {
        self.registry.clone()
    }

    /// Fresh label for a new window.
    pub fn next_label(&self) -> String {
        format!("deck-{}", self.next_id.fetch_add(1, Ordering::Relaxed))
    }

    /// The deck a window label belongs to, with its mode.
    pub fn archive_for(&self, label: &str) -> Option<(PathBuf, Mode)> {
        self.slots
            .lock()
            .unwrap()
            .get(label)
            .map(|slot| (slot.archive.clone(), slot.mode))
    }

    /// All open window labels, decks and presenters alike.
    pub fn labels(&self) -> Vec<String> {
        self.slots.lock().unwrap().keys().cloned().collect()
    }

    /// Whether no deck window is open.
    pub fn is_idle(&self) -> bool {
        self.slots.lock().unwrap().is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manager() -> Manager {
        Manager::new(Arc::new(protocol::Registry::default()))
    }

    fn site() -> Site {
        Site {
            root: PathBuf::from("/tmp/deck"),
            base: "/".to_string(),
            entry: "index.html".to_string(),
        }
    }

    #[test]
    fn bind_then_find_round_trips() {
        let manager = manager();
        let archive = PathBuf::from("/tmp/a.slidevdeck");
        manager.bind("deck-1", archive.clone(), Mode::Deck);

        assert_eq!(manager.find(&archive, Mode::Deck), Some("deck-1".into()));
        assert_eq!(manager.find(&archive, Mode::Presenter), None);
        let other = PathBuf::from("/tmp/b.slidevdeck");
        assert_eq!(manager.find(&other, Mode::Deck), None);
    }

    #[test]
    fn same_archive_can_hold_both_modes() {
        let manager = manager();
        let archive = PathBuf::from("/tmp/a.slidevdeck");
        manager.bind("deck-1", archive.clone(), Mode::Deck);
        manager.bind("deck-2", archive.clone(), Mode::Presenter);

        assert_eq!(manager.find(&archive, Mode::Deck), Some("deck-1".into()));
        assert_eq!(
            manager.find(&archive, Mode::Presenter),
            Some("deck-2".into())
        );
        assert!(!manager.is_idle());
    }

    #[test]
    fn forget_drops_only_that_mode() {
        let manager = manager();
        let archive = PathBuf::from("/tmp/a.slidevdeck");
        manager.bind("deck-1", archive.clone(), Mode::Deck);
        manager.bind("deck-2", archive.clone(), Mode::Presenter);

        manager.forget(&archive, Mode::Deck);
        assert_eq!(manager.find(&archive, Mode::Deck), None);
        assert_eq!(
            manager.find(&archive, Mode::Presenter),
            Some("deck-2".into())
        );
    }

    #[test]
    fn forget_removes_the_stale_site_too() {
        let manager = manager();
        let registry = manager.registry();
        let archive = PathBuf::from("/tmp/a.slidevdeck");
        manager.mount("deck-1", site());
        manager.bind("deck-1", archive.clone(), Mode::Deck);

        manager.forget(&archive, Mode::Deck);
        assert!(registry.get("deck-1").is_none());
    }

    #[test]
    fn detach_removes_site_and_slot() {
        let manager = manager();
        let registry = manager.registry();
        let archive = PathBuf::from("/tmp/a.slidevdeck");
        manager.mount("deck-1", site());
        manager.bind("deck-1", archive, Mode::Deck);

        manager.detach("deck-1");
        assert!(manager.is_idle());
        assert_eq!(manager.archive_for("deck-1"), None);
        assert!(registry.get("deck-1").is_none());
    }

    #[test]
    fn archive_for_reports_mode() {
        let manager = manager();
        let archive = PathBuf::from("/tmp/a.slidevdeck");
        manager.bind("deck-7", archive.clone(), Mode::Presenter);
        assert_eq!(
            manager.archive_for("deck-7"),
            Some((archive, Mode::Presenter))
        );
        assert_eq!(manager.archive_for("deck-8"), None);
    }

    #[test]
    fn labels_list_everything_and_ids_advance() {
        let manager = manager();
        assert_eq!(manager.next_label(), "deck-1");
        assert_eq!(manager.next_label(), "deck-2");
        manager.bind("deck-1", PathBuf::from("/a"), Mode::Deck);
        manager.bind("deck-2", PathBuf::from("/b"), Mode::Presenter);
        let mut labels = manager.labels();
        labels.sort();
        assert_eq!(labels, vec!["deck-1".to_string(), "deck-2".to_string()]);
    }
}
