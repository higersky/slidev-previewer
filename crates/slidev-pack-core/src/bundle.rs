//! Portable single-file bundles: the previewer binary with one deck
//! appended.
//!
//! Layout of the produced file:
//!
//! ```text
//! <slidev-preview.exe bytes><deck.slidevdeck bytes><trailer: 32 bytes>
//! ```
//!
//! The trailer is a little-endian `[u64; 4]`: magic, format version, length
//! of the binary, and length of the deck. The previewer reads the trailer of
//! its own executable at startup, and if it finds one, opens that deck.
//! The binary is not modified: Windows still loads it as a normal PE file.
//! Authenticode signatures are not supported, since the signature covers
//! the whole file and appended bytes would invalidate it.

use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::error::{Error, Result};
use crate::BUNDLE_TRAILER_SIZE;

/// First word of the trailer, identifying the format ("SLIDECK1").
pub const EMBEDDED_DECK_MAGIC: u64 = 0x534c_4944_4543_4b31;
/// Version of the trailer layout.
const BUNDLE_FORMAT_VERSION: u64 = 1;

/// A deck appended to an executable file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmbeddedDeck {
    /// Byte offset of the deck archive within the file.
    pub offset: u64,
    /// Length of the deck archive in bytes.
    pub len: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct BundleSummary {
    pub output: PathBuf,
    /// Title of the embedded deck, from its manifest or `<title>`.
    pub title: Option<String>,
    pub viewer_bytes: u64,
    pub deck_bytes: u64,
    pub bundle_bytes: u64,
}

/// Append `deck` to the previewer binary at `viewer` and write `output`.
///
/// `output` must not be `viewer` or `deck`: both are read while the bundle
/// is written, and `viewer` may be a running executable.
pub fn bundle(viewer: &Path, deck: &Path, output: &Path, force: bool) -> Result<BundleSummary> {
    if !viewer.is_file() {
        return Err(Error::invalid(
            "core.viewer_missing",
            &[("path", viewer.display().to_string())],
        ));
    }
    if !deck.is_file() {
        return Err(Error::invalid(
            "core.file_missing",
            &[("path", deck.display().to_string())],
        ));
    }
    if output.exists() && !force {
        return Err(Error::invalid(
            "core.output_exists",
            &[("path", output.display().to_string())],
        ));
    }
    let file_name = output.file_name().ok_or_else(|| {
        Error::invalid(
            "core.invalid_output",
            &[("path", output.display().to_string())],
        )
    })?;
    let parent = output
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let output_abs = parent.canonicalize()?.join(file_name);
    let viewer_abs = viewer.canonicalize()?;
    let deck_abs = deck.canonicalize()?;
    if output_abs == viewer_abs || output_abs == deck_abs {
        return Err(Error::invalid("core.bundle_output_conflict", &[]));
    }
    // Validate before writing anything, so a broken deck never produces a
    // half-useful exe.
    let info = crate::inspect(deck)?;

    let viewer_bytes = fs::metadata(&viewer_abs)?.len();
    let deck_bytes = fs::metadata(&deck_abs)?.len();
    let tmp = output_abs.with_file_name(format!(
        ".{}.bundle-{}.tmp",
        file_name.to_string_lossy(),
        std::process::id()
    ));

    // Same write-then-rename discipline as `pack`: no partial bundle is
    // ever visible at `output`.
    let written = (|| -> Result<()> {
        let mut target = File::create(&tmp)?;
        io::copy(&mut File::open(&viewer_abs)?, &mut target)?;
        io::copy(&mut File::open(&deck_abs)?, &mut target)?;
        target.write_all(&trailer(viewer_bytes, deck_bytes))?;
        target.sync_all()?;
        Ok(())
    })();
    if let Err(error) = written {
        let _ = fs::remove_file(&tmp);
        return Err(error);
    }
    if output_abs.exists() {
        fs::remove_file(&output_abs)?;
    }
    if let Err(error) = fs::rename(&tmp, &output_abs) {
        let _ = fs::remove_file(&tmp);
        return Err(error.into());
    }

    let bundle_bytes = fs::metadata(&output_abs)?.len();
    Ok(BundleSummary {
        // Report the path as given, not its canonical form: on Windows that
        // starts with `\\?\`.
        output: output.to_path_buf(),
        viewer_bytes,
        deck_bytes,
        bundle_bytes,
        title: info.manifest.and_then(|manifest| manifest.title),
    })
}

/// Read the trailer of `file` and report the deck appended to it, if any.
///
/// A file shorter than the trailer, or one whose last bytes are not a
/// trailer describing the file's own layout, yields `Ok(None)`.
pub fn embedded_deck(file: &Path) -> Result<Option<EmbeddedDeck>> {
    let mut file = File::open(file)?;
    let len = file.metadata()?.len();
    if len < BUNDLE_TRAILER_SIZE {
        return Ok(None);
    }
    let mut trailer = [0u8; BUNDLE_TRAILER_SIZE as usize];
    file.seek(SeekFrom::Start(len - BUNDLE_TRAILER_SIZE))?;
    file.read_exact(&mut trailer)?;
    let Some(deck) = decode_trailer(&trailer) else {
        return Ok(None);
    };
    // The deck must end exactly where the trailer begins.
    if deck.offset.saturating_add(deck.len) != len - BUNDLE_TRAILER_SIZE {
        return Ok(None);
    }
    Ok(Some(deck))
}

/// Decode the trailer words into the embedded deck's location.
fn decode_trailer(trailer: &[u8; BUNDLE_TRAILER_SIZE as usize]) -> Option<EmbeddedDeck> {
    let words: [u64; 4] = std::array::from_fn(|index| {
        u64::from_le_bytes(trailer[index * 8..index * 8 + 8].try_into().unwrap())
    });
    let [magic, version, viewer_len, deck_len] = words;
    if magic != EMBEDDED_DECK_MAGIC || version != BUNDLE_FORMAT_VERSION {
        return None;
    }
    if viewer_len == 0 || deck_len == 0 {
        return None;
    }
    Some(EmbeddedDeck {
        offset: viewer_len,
        len: deck_len,
    })
}

/// Serialize the trailer words.
fn trailer(viewer_len: u64, deck_len: u64) -> [u8; BUNDLE_TRAILER_SIZE as usize] {
    let mut bytes = [0u8; BUNDLE_TRAILER_SIZE as usize];
    for (index, word) in [
        EMBEDDED_DECK_MAGIC,
        BUNDLE_FORMAT_VERSION,
        viewer_len,
        deck_len,
    ]
    .into_iter()
    .enumerate()
    {
        bytes[index * 8..index * 8 + 8].copy_from_slice(&word.to_le_bytes());
    }
    bytes
}
