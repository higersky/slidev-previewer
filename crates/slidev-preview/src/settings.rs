//! Persistent application settings shared with the preview servers.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use serde::{Deserialize, Serialize};

use crate::document::valid_lang;
use crate::i18n::f;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub language_override: Option<String>,
}

#[derive(Debug, Default)]
struct Inner {
    path: Option<PathBuf>,
    settings: Settings,
}

pub struct SettingsStore {
    inner: RwLock<Inner>,
}

impl SettingsStore {
    pub fn empty() -> Self {
        Self {
            inner: RwLock::new(Inner::default()),
        }
    }

    /// Bind the store to a file and load its contents.
    pub fn load_from(&self, path: PathBuf) {
        let settings = load(&path);
        let mut inner = self.inner.write().unwrap();
        inner.path = Some(path);
        inner.settings = settings;
    }

    pub fn language_override(&self) -> Option<String> {
        self.inner
            .read()
            .unwrap()
            .settings
            .language_override
            .clone()
    }

    pub fn set_language_override(&self, value: Option<String>) -> Result<(), String> {
        let value = normalize(value)?;
        let mut inner = self.inner.write().unwrap();
        inner.settings.language_override = value;
        if let Some(path) = &inner.path {
            persist(path, &inner.settings)?;
        }
        Ok(())
    }
}

fn normalize(value: Option<String>) -> Result<Option<String>, String> {
    match value {
        None => Ok(None),
        Some(value) if value.trim().is_empty() => Ok(None),
        Some(value) if valid_lang(&value) => Ok(Some(value)),
        Some(value) => Err(f("preview.settings.invalid_language", &[("value", &value)])),
    }
}

fn load(path: &Path) -> Settings {
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

fn persist(path: &Path, settings: &Settings) -> Result<(), String> {
    let context = |error: std::io::Error| {
        f(
            "preview.settings.save_failed",
            &[("error", &error.to_string())],
        )
    };
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(context)?;
    }
    let json = serde_json::to_vec_pretty(settings).map_err(|error| {
        f(
            "preview.settings.save_failed",
            &[("error", &error.to_string())],
        )
    })?;
    let temporary = path.with_extension("json.tmp");
    fs::write(&temporary, json).map_err(context)?;
    fs::rename(&temporary, path).map_err(context)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persists_language_override() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("settings.json");

        let store = SettingsStore::empty();
        store.load_from(path.clone());
        store
            .set_language_override(Some("zh-CN".to_string()))
            .unwrap();

        let reloaded = SettingsStore::empty();
        reloaded.load_from(path);
        assert_eq!(reloaded.language_override().as_deref(), Some("zh-CN"));

        reloaded.set_language_override(None).unwrap();
        assert_eq!(reloaded.language_override(), None);
    }

    #[test]
    fn rejects_invalid_language_codes() {
        let store = SettingsStore::empty();
        assert!(store
            .set_language_override(Some("zh CN".to_string()))
            .is_err());
        assert!(store
            .set_language_override(Some("../../etc".to_string()))
            .is_err());
        assert!(store
            .set_language_override(Some("zh-CN".to_string()))
            .is_ok());
    }

    #[test]
    fn works_without_a_file() {
        let store = SettingsStore::empty();
        store.set_language_override(Some("ja".to_string())).unwrap();
        assert_eq!(store.language_override().as_deref(), Some("ja"));
    }
}
