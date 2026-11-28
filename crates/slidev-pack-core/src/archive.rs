use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use serde::Serialize;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::error::{Error, Result};
use crate::html;
use crate::manifest::Manifest;
use crate::{DEFAULT_ENTRY, EXTENSION, MANIFEST_NAME, MAX_FILES, MAX_TOTAL_BYTES};

const MANIFEST_READ_LIMIT: u64 = 1024 * 1024;
const HTML_READ_LIMIT: u64 = 2 * 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
pub struct PackSummary {
    pub output: PathBuf,
    /// Deck files packed (the manifest itself is not counted).
    pub files: u64,
    /// Uncompressed size of the packed deck files.
    pub bytes: u64,
    /// Size of the resulting archive.
    pub archive_bytes: u64,
    pub title: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UnpackSummary {
    pub dest: PathBuf,
    pub files: u64,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct InspectInfo {
    pub manifest: Option<Manifest>,
    pub entry: String,
    pub files: u64,
    pub total_bytes: u64,
    pub archive_bytes: u64,
}

pub(crate) struct ExtractStats {
    files: u64,
    bytes: u64,
}

/// Pack a built Slidev `dist` directory into a single `.slidevdeck` archive.
pub fn pack(dist: &Path, output: &Path, title: Option<String>, force: bool) -> Result<PackSummary> {
    if !dist.is_dir() {
        return Err(Error::invalid(
            "core.not_a_directory",
            &[("path", dist.display().to_string())],
        ));
    }
    let index = dist.join(DEFAULT_ENTRY);
    if !index.is_file() {
        return Err(Error::invalid(
            "core.index_missing",
            &[("path", dist.display().to_string())],
        ));
    }
    if dist.join(MANIFEST_NAME).exists() {
        return Err(Error::invalid(
            "core.manifest_conflict",
            &[("file", MANIFEST_NAME.to_string())],
        ));
    }
    if output.exists() && !force {
        return Err(Error::invalid(
            "core.output_exists",
            &[("path", output.display().to_string())],
        ));
    }

    let dist_root = dist.canonicalize()?;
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
    let parent = parent.canonicalize()?;
    let output_abs = parent.join(file_name);
    if output_abs.starts_with(&dist_root) {
        return Err(Error::invalid("core.output_inside_source", &[]));
    }

    let mut files = Vec::new();
    collect_files(&dist_root, &mut files)?;
    if files.len() as u64 > MAX_FILES {
        return Err(Error::invalid(
            "core.too_many_files",
            &[("limit", MAX_FILES.to_string())],
        ));
    }

    let detected_title = read_limited(&index, HTML_READ_LIMIT)
        .ok()
        .and_then(|html| html::detect_title(&html));
    let title = title.or(detected_title);
    let manifest = Manifest::new(DEFAULT_ENTRY.to_string(), title.clone());
    let manifest_json = serde_json::to_vec_pretty(&manifest)?;

    let tmp_name = format!(
        ".{}.tmp-{}",
        file_name.to_string_lossy(),
        std::process::id()
    );
    let tmp = parent.join(tmp_name);

    let written = write_archive(&dist_root, &files, &manifest_json, &tmp);
    if let Err(error) = written {
        let _ = fs::remove_file(&tmp);
        return Err(error);
    }

    if output.exists() {
        fs::remove_file(output)?;
    }
    if let Err(error) = fs::rename(&tmp, output) {
        let _ = fs::remove_file(&tmp);
        return Err(error.into());
    }

    let archive_bytes = fs::metadata(output)?.len();
    let bytes = files.iter().try_fold(0u64, |total, path| {
        Ok::<_, Error>(total + fs::metadata(path)?.len())
    })?;

    Ok(PackSummary {
        output: output.to_path_buf(),
        files: files.len() as u64,
        bytes,
        archive_bytes,
        title,
    })
}

fn write_archive(root: &Path, files: &[PathBuf], manifest: &[u8], path: &Path) -> Result<()> {
    let file = File::create(path)?;
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .unix_permissions(0o644);

    zip.start_file(MANIFEST_NAME, options)?;
    zip.write_all(manifest)?;

    for file_path in files {
        let name = archive_name(root, file_path)?;
        zip.start_file(name, options)?;
        let mut source = File::open(file_path)?;
        io::copy(&mut source, &mut zip)?;
    }

    let file = zip.finish()?;
    file.sync_all()?;
    Ok(())
}

fn archive_name(root: &Path, path: &Path) -> Result<String> {
    let relative = path.strip_prefix(root).map_err(|_| {
        Error::invalid(
            "core.file_outside_source",
            &[("path", path.display().to_string())],
        )
    })?;
    let mut name = String::new();
    for component in relative.components() {
        let std::path::Component::Normal(part) = component else {
            return Err(Error::invalid(
                "core.unpackable_path",
                &[("path", relative.display().to_string())],
            ));
        };
        if !name.is_empty() {
            name.push('/');
        }
        name.push_str(&part.to_string_lossy());
    }
    if name.is_empty() {
        return Err(Error::invalid(
            "core.unpackable_path",
            &[("path", relative.display().to_string())],
        ));
    }
    Ok(name)
}

fn collect_files(root: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let file_type = entry.file_type()?;
            let path = entry.path();
            if file_type.is_symlink() {
                return Err(Error::invalid(
                    "core.symlink_unsupported",
                    &[("path", path.display().to_string())],
                ));
            }
            if file_type.is_dir() {
                stack.push(path);
            } else if file_type.is_file() {
                out.push(path);
            }
        }
    }
    out.sort();
    Ok(())
}

/// Extract an archive into `dest`. Existing files are overwritten.
pub fn unpack(archive: &Path, dest: &Path, force: bool) -> Result<UnpackSummary> {
    let manifest = read_manifest(archive)?;
    if let Some(manifest) = &manifest {
        manifest.validate()?;
    }

    if dest.exists() {
        if !dest.is_dir() {
            return Err(Error::invalid(
                "core.dest_not_directory",
                &[("path", dest.display().to_string())],
            ));
        }
        if !force && fs::read_dir(dest)?.next().is_some() {
            return Err(Error::invalid(
                "core.dest_not_empty",
                &[("path", dest.display().to_string())],
            ));
        }
    } else {
        fs::create_dir_all(dest)?;
    }

    let stats = extract_zip(archive, dest)?;
    let entry = entry_of(manifest.as_ref());
    if !dest.join(&entry).is_file() {
        return Err(Error::invalid("core.entry_missing", &[("entry", entry)]));
    }

    Ok(UnpackSummary {
        dest: dest.to_path_buf(),
        files: stats.files,
        bytes: stats.bytes,
    })
}

/// Read archive metadata without extracting anything.
pub fn inspect(archive: &Path) -> Result<InspectInfo> {
    let manifest = read_manifest(archive)?;
    if let Some(manifest) = &manifest {
        manifest.validate()?;
    }

    let file = File::open(archive)?;
    let mut zip = ZipArchive::new(file)?;
    let mut files = 0u64;
    let mut total_bytes = 0u64;
    for index in 0..zip.len() {
        let entry = zip.by_index(index)?;
        if entry.is_dir()
            || entry
                .name()
                .map(|name| name == MANIFEST_NAME)
                .unwrap_or(false)
        {
            continue;
        }
        files += 1;
        total_bytes = total_bytes.saturating_add(entry.size());
    }

    Ok(InspectInfo {
        entry: entry_of(manifest.as_ref()),
        manifest,
        files,
        total_bytes,
        archive_bytes: fs::metadata(archive)?.len(),
    })
}

fn entry_of(manifest: Option<&Manifest>) -> String {
    manifest
        .map(|manifest| manifest.entry.clone())
        .unwrap_or_else(|| DEFAULT_ENTRY.to_string())
}

pub(crate) fn read_manifest(archive: &Path) -> Result<Option<Manifest>> {
    let file = File::open(archive)?;
    let mut zip = ZipArchive::new(file)?;
    let Some(index) = zip.index_for_name(MANIFEST_NAME) else {
        return Ok(None);
    };
    let mut entry = zip.by_index(index)?;
    if entry.size() > MANIFEST_READ_LIMIT {
        return Err(Error::invalid("core.manifest_too_large", &[]));
    }
    let mut raw = String::new();
    entry.read_to_string(&mut raw)?;
    let manifest: Manifest = serde_json::from_str(&raw)?;
    Ok(Some(manifest))
}

pub(crate) fn extract_zip(archive: &Path, dest: &Path) -> Result<ExtractStats> {
    let file = File::open(archive)?;
    let mut zip = ZipArchive::new(file)?;
    if zip.len() as u64 > MAX_FILES {
        return Err(Error::invalid(
            "core.archive_too_many_files",
            &[("limit", MAX_FILES.to_string())],
        ));
    }

    let mut files = 0u64;
    let mut bytes = 0u64;
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index)?;
        let Some(relative) = entry.enclosed_name() else {
            let name = entry
                .name()
                .map(|name| name.into_owned())
                .unwrap_or_default();
            return Err(Error::invalid(
                "core.archive_illegal_path",
                &[("name", name)],
            ));
        };
        if entry.is_symlink() {
            return Err(Error::invalid(
                "core.archive_symlink",
                &[("path", relative.display().to_string())],
            ));
        }
        if entry.is_dir() {
            fs::create_dir_all(dest.join(&relative))?;
            continue;
        }

        let is_manifest = entry
            .name()
            .map(|name| name == MANIFEST_NAME)
            .unwrap_or(false);
        if !is_manifest {
            bytes = bytes
                .checked_add(entry.size())
                .ok_or_else(|| Error::invalid("core.size_overflow", &[]))?;
        }
        if bytes > MAX_TOTAL_BYTES {
            return Err(Error::invalid(
                "core.archive_too_large",
                &[(
                    "limit",
                    (MAX_TOTAL_BYTES / (1024 * 1024 * 1024)).to_string(),
                )],
            ));
        }

        let target = dest.join(&relative);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut output = File::create(&target)?;
        io::copy(&mut entry, &mut output)?;

        if !is_manifest {
            files += 1;
        }
    }

    Ok(ExtractStats { files, bytes })
}

fn read_limited(path: &Path, limit: u64) -> Result<String> {
    let file = File::open(path)?;
    let mut raw = String::new();
    file.take(limit).read_to_string(&mut raw)?;
    Ok(raw)
}

/// Suggest `<project>/<project>.slidevdeck` for a given `dist` directory.
pub fn suggest_output(dist: &Path) -> PathBuf {
    let dist = dist.canonicalize().unwrap_or_else(|_| dist.to_path_buf());
    let project_name = if dist.file_name().is_some_and(|name| name == "dist") {
        dist.parent()
            .and_then(|parent| parent.file_name())
            .unwrap_or_else(|| std::ffi::OsStr::new("deck"))
            .to_os_string()
    } else {
        dist.file_name()
            .unwrap_or_else(|| std::ffi::OsStr::new("deck"))
            .to_os_string()
    };
    let parent = dist.parent().unwrap_or_else(|| Path::new("."));
    parent.join(format!("{}.{}", project_name.to_string_lossy(), EXTENSION))
}
