use std::path::{Component, Path};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::FORMAT_ID;
use crate::FORMAT_VERSION;

/// Metadata stored as `slidev-pack.json` at the archive root.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    /// Always [`FORMAT_ID`].
    pub format: String,
    /// Archive format version.
    pub version: u32,
    /// Entry document, relative to the archive root.
    pub entry: String,
    /// Human readable deck title, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// RFC 3339 timestamp of packing.
    pub packed_at: String,
    /// Producing tool and version.
    pub packager: String,
}

impl Manifest {
    pub fn new(entry: String, title: Option<String>) -> Self {
        let packed_at = time::OffsetDateTime::now_utc()
            .format(&time::format_description::well_known::Rfc3339)
            .unwrap_or_default();
        Self {
            format: FORMAT_ID.to_string(),
            version: FORMAT_VERSION,
            entry,
            title,
            packed_at,
            packager: format!("slidev-pack {}", env!("CARGO_PKG_VERSION")),
        }
    }

    /// Check that this manifest describes an archive this build can open.
    pub fn validate(&self) -> Result<()> {
        if self.format != FORMAT_ID {
            return Err(Error::invalid(
                "core.wrong_format",
                &[("format", self.format.clone())],
            ));
        }
        if self.version > FORMAT_VERSION {
            return Err(Error::invalid(
                "core.format_too_new",
                &[
                    ("version", self.version.to_string()),
                    ("supported", FORMAT_VERSION.to_string()),
                ],
            ));
        }
        validate_entry(&self.entry)?;
        Ok(())
    }
}

/// Reject absolute paths, `..` and platform prefixes as archive entry points.
pub fn validate_entry(entry: &str) -> Result<()> {
    let path = Path::new(entry);
    let valid = !entry.is_empty()
        && !path.is_absolute()
        && path
            .components()
            .all(|component| matches!(component, Component::Normal(_)));
    if valid {
        Ok(())
    } else {
        Err(Error::invalid(
            "core.invalid_entry",
            &[("entry", entry.to_string())],
        ))
    }
}
