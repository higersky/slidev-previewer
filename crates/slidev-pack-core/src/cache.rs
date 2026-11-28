use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use sha2::{Digest, Sha256};

use crate::archive::{extract_zip, read_manifest};
use crate::error::{Error, Result};
use crate::html;
use crate::manifest::Manifest;
use crate::{DEFAULT_ENTRY, FORMAT_VERSION};

const MARKER: &str = ".complete";
/// Prefix of an in-progress extraction, renamed away once it is complete.
const TEMP_PREFIX: &str = ".tmp-";
/// Prefix shared by every published extraction directory.
const VERSION_PREFIX: &str = "v";

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// A deck extracted into the content-addressed cache.
#[derive(Debug, Clone)]
pub struct CachedDeck {
    pub root: PathBuf,
    /// SHA-256 of the archive this deck was extracted from.
    pub hash: String,
    pub entry: String,
    pub base: String,
    pub title: String,
}

/// Extract `archive` into `<cache_root>/v<format>-<sha256>/`.
///
/// Repeated calls for the same archive reuse the previous extraction. The
/// directory is published atomically, so concurrent readers never observe a
/// half-extracted deck.
pub fn extract_cached(archive: &Path, cache_root: &Path) -> Result<CachedDeck> {
    if !archive.is_file() {
        return Err(Error::invalid(
            "core.file_missing",
            &[("path", archive.display().to_string())],
        ));
    }

    let hash = hash_file(archive)?;
    let root = cache_root.join(format!("v{FORMAT_VERSION}-{hash}"));

    let manifest = read_manifest(archive)?;
    if let Some(manifest) = &manifest {
        manifest.validate()?;
    }
    let entry = manifest
        .as_ref()
        .map(|manifest| manifest.entry.clone())
        .unwrap_or_else(|| DEFAULT_ENTRY.to_string());

    if root.join(MARKER).is_file() && root.join(&entry).is_file() {
        return cached_deck(root, hash, entry, manifest);
    }
    if root.exists() {
        fs::remove_dir_all(&root)?;
    }

    fs::create_dir_all(cache_root)?;
    let tmp = cache_root.join(format!(
        ".tmp-{}-{}",
        std::process::id(),
        TEMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir_all(&tmp)?;

    let result = (|| -> Result<()> {
        extract_zip(archive, &tmp)?;
        if !tmp.join(&entry).is_file() {
            return Err(Error::invalid(
                "core.entry_missing",
                &[("entry", entry.clone())],
            ));
        }
        fs::write(tmp.join(MARKER), b"")?;
        Ok(())
    })();

    if let Err(error) = result {
        let _ = fs::remove_dir_all(&tmp);
        return Err(error);
    }

    match fs::rename(&tmp, &root) {
        Ok(()) => {}
        Err(error) if root.is_dir() => {
            // Another process published the same archive first.
            let _ = fs::remove_dir_all(&tmp);
            let _ = error;
        }
        Err(error) => {
            let _ = fs::remove_dir_all(&tmp);
            return Err(error.into());
        }
    }

    cached_deck(root, hash, entry, manifest)
}

/// Delete cache directories that are not wanted any more.
///
/// Always removed: crash-left `.tmp-*` extraction directories older than an
/// hour (a younger one may belong to an extraction still running) and decks
/// published for another format version.
///
/// With `keep`, decks of the current version whose archive hash is not in
/// the list are removed as well; `None` leaves every current deck alone.
///
/// Returns how many directories were removed. Unreadable entries and failed
/// removals are ignored: a leftover directory costs disk space, nothing else.
pub fn prune(cache_root: &Path, now: std::time::SystemTime, keep: Option<&[String]>) -> usize {
    let current = format!("{VERSION_PREFIX}{FORMAT_VERSION}-");
    let hour = std::time::Duration::from_secs(60 * 60);
    let Ok(entries) = fs::read_dir(cache_root) else {
        return 0;
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        let stale = if name.starts_with(TEMP_PREFIX) {
            let Some(modified) = entry.metadata().ok().and_then(|meta| meta.modified().ok()) else {
                continue;
            };
            now.duration_since(modified).is_ok_and(|age| age > hour)
        } else if name.starts_with(&current) {
            keep.is_some_and(|keep| !keep.iter().any(|hash| name == format!("{current}{hash}")))
        } else {
            name.starts_with(VERSION_PREFIX)
        };
        if stale && fs::remove_dir_all(entry.path()).is_ok() {
            removed += 1;
        }
    }
    removed
}

fn cached_deck(
    root: PathBuf,
    hash: String,
    entry: String,
    manifest: Option<Manifest>,
) -> Result<CachedDeck> {
    let index = fs::read_to_string(root.join(&entry)).unwrap_or_default();
    let title = manifest
        .as_ref()
        .and_then(|manifest| manifest.title.clone())
        .or_else(|| html::detect_title(&index))
        .unwrap_or_else(|| crate::i18n::t("core.untitled").to_string());
    let base = html::detect_base(&index);
    Ok(CachedDeck {
        root,
        hash,
        entry,
        base,
        title,
    })
}

fn hash_file(path: &Path) -> Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(hex, "{byte:02x}");
    }
    Ok(hex)
}
