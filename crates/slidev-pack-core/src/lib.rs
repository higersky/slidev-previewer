//! Archive format and I/O for packaged Slidev static builds.
//!
//! A `.slidevdeck` file is a plain ZIP archive containing the full contents of a
//! Slidev `dist` directory plus a `slidev-pack.json` manifest at the archive root.

mod archive;
mod bundle;
mod cache;
mod error;
mod html;
pub mod i18n;
mod manifest;

pub use archive::{inspect, pack, suggest_output, unpack, InspectInfo, PackSummary, UnpackSummary};
pub use bundle::{bundle, embedded_deck, BundleSummary, EmbeddedDeck};
pub use cache::{extract_cached, prune, CachedDeck};
pub use error::{Error, Result};
pub use html::{detect_base, detect_title};
pub use manifest::Manifest;

/// Archive file extension (without the leading dot).
pub const EXTENSION: &str = "slidevdeck";

/// Size in bytes of the trailer appended after the embedded deck.
pub const BUNDLE_TRAILER_SIZE: u64 = 32;

/// Manifest file name at the archive root.
pub const MANIFEST_NAME: &str = "slidev-pack.json";

/// Value of [`Manifest::format`] for files produced by this crate.
pub const FORMAT_ID: &str = "slidev-deck";

/// Current archive format version.
pub const FORMAT_VERSION: u32 = 1;

/// Entry file used when an archive has no manifest.
pub const DEFAULT_ENTRY: &str = "index.html";

/// Upper bound on the number of file entries accepted during extraction.
pub const MAX_FILES: u64 = 100_000;

/// Upper bound on the total uncompressed size accepted during extraction.
pub const MAX_TOTAL_BYTES: u64 = 4 * 1024 * 1024 * 1024;
