use std::fs;
use std::io::Write;
use std::path::Path;

use slidev_pack_core::i18n::{format, t};
use slidev_pack_core::{
    extract_cached, inspect, pack, prune, suggest_output, unpack, EXTENSION, FORMAT_VERSION,
};

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for byte in data {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

/// Write a minimal single-entry ZIP. Used to build archives with hostile names
/// that `zip::ZipWriter` would sanitize.
fn push_u16(buffer: &mut Vec<u8>, value: u16) {
    buffer.extend_from_slice(&value.to_le_bytes());
}

fn push_u32(buffer: &mut Vec<u8>, value: u32) {
    buffer.extend_from_slice(&value.to_le_bytes());
}

fn write_raw_zip(path: &Path, name: &str, data: &[u8]) {
    let name = name.as_bytes();
    let crc = crc32(data);
    let mut bytes = Vec::new();

    // Local file header.
    bytes.extend_from_slice(b"PK\x03\x04");
    push_u16(&mut bytes, 20);
    push_u16(&mut bytes, 0);
    push_u16(&mut bytes, 0); // stored
    push_u16(&mut bytes, 0);
    push_u16(&mut bytes, 0);
    push_u32(&mut bytes, crc);
    push_u32(&mut bytes, data.len() as u32);
    push_u32(&mut bytes, data.len() as u32);
    push_u16(&mut bytes, name.len() as u16);
    push_u16(&mut bytes, 0);
    bytes.extend_from_slice(name);
    bytes.extend_from_slice(data);

    // Central directory.
    let central_offset = bytes.len() as u32;
    bytes.extend_from_slice(b"PK\x01\x02");
    push_u16(&mut bytes, 20);
    push_u16(&mut bytes, 20);
    push_u16(&mut bytes, 0);
    push_u16(&mut bytes, 0);
    push_u16(&mut bytes, 0);
    push_u16(&mut bytes, 0);
    push_u32(&mut bytes, crc);
    push_u32(&mut bytes, data.len() as u32);
    push_u32(&mut bytes, data.len() as u32);
    push_u16(&mut bytes, name.len() as u16);
    push_u16(&mut bytes, 0);
    push_u16(&mut bytes, 0);
    push_u16(&mut bytes, 0);
    push_u16(&mut bytes, 0);
    push_u32(&mut bytes, 0);
    push_u32(&mut bytes, 0);
    bytes.extend_from_slice(name);

    let central_size = bytes.len() as u32 - central_offset;
    bytes.extend_from_slice(b"PK\x05\x06");
    push_u16(&mut bytes, 0);
    push_u16(&mut bytes, 0);
    push_u16(&mut bytes, 1);
    push_u16(&mut bytes, 1);
    push_u32(&mut bytes, central_size);
    push_u32(&mut bytes, central_offset);
    push_u16(&mut bytes, 0);

    let mut file = fs::File::create(path).unwrap();
    file.write_all(&bytes).unwrap();
}

fn write_deck(dist: &Path) {
    fs::create_dir_all(dist.join("assets")).unwrap();
    fs::create_dir_all(dist.join("nested/deep")).unwrap();
    fs::write(
        dist.join("index.html"),
        r#"<!doctype html><html><head><title>测试演示 &amp; 更多</title></head>
<body><script type="module" src="/assets/index-abc.js"></script></body></html>"#,
    )
    .unwrap();
    fs::write(dist.join("assets/index-abc.js"), "console.log('slidev')").unwrap();
    fs::write(dist.join("nested/deep/data.bin"), [0u8, 1, 2, 3, 255]).unwrap();
}

#[test]
fn pack_and_unpack_roundtrip() {
    let temp = tempfile::tempdir().unwrap();
    let dist = temp.path().join("project/dist");
    write_deck(&dist);

    let output = temp.path().join("project/demo.slidevdeck");
    let summary = pack(&dist, &output, None, false).unwrap();
    assert_eq!(summary.files, 3);
    assert_eq!(summary.title.as_deref(), Some("测试演示 & 更多"));
    assert!(output.is_file());
    assert!(summary.archive_bytes > 0);

    let info = inspect(&output).unwrap();
    assert_eq!(info.files, 3);
    assert_eq!(info.entry, "index.html");
    let manifest = info.manifest.as_ref().unwrap();
    assert_eq!(manifest.format, "slidev-deck");
    assert_eq!(manifest.version, 1);
    assert_eq!(manifest.title.as_deref(), Some("测试演示 & 更多"));

    let dest = temp.path().join("unpacked");
    let unpacked = unpack(&output, &dest, false).unwrap();
    assert_eq!(unpacked.files, 3);

    assert_eq!(
        fs::read(dest.join("assets/index-abc.js")).unwrap(),
        b"console.log('slidev')"
    );
    assert_eq!(
        fs::read(dest.join("nested/deep/data.bin")).unwrap(),
        [0u8, 1, 2, 3, 255]
    );
    assert!(dest.join("slidev-pack.json").is_file());
}

#[test]
fn pack_refuses_to_write_inside_source() {
    let temp = tempfile::tempdir().unwrap();
    let dist = temp.path().join("dist");
    write_deck(&dist);
    let error = pack(&dist, &dist.join("inside.slidevdeck"), None, false).unwrap_err();
    // Catalog-driven: the assertion must not hardcode localized text.
    assert_eq!(
        error.to_string(),
        t("core.output_inside_source"),
        "message must come from the catalog"
    );
}

#[test]
fn pack_requires_index_html() {
    let temp = tempfile::tempdir().unwrap();
    let dist = temp.path().join("dist");
    fs::create_dir_all(&dist).unwrap();
    let error = pack(&dist, &temp.path().join("out.slidevdeck"), None, false).unwrap_err();
    assert!(error.to_string().contains("index.html"));
}

#[test]
fn unpack_rejects_path_traversal() {
    let temp = tempfile::tempdir().unwrap();
    let archive = temp.path().join("evil.slidevdeck");
    write_raw_zip(&archive, "../evil.txt", b"pwned");
    let dest = temp.path().join("dest");

    let error = unpack(&archive, &dest, false).unwrap_err();
    assert!(
        error
            .to_string()
            .starts_with(&format("core.archive_illegal_path", &[("name", "")][..])),
        "{error}"
    );
    assert!(error.to_string().contains("../evil.txt"), "{error}");
    assert!(!temp.path().join("evil.txt").exists());
}

#[test]
fn cache_is_reused_for_identical_archives() {
    let temp = tempfile::tempdir().unwrap();
    let dist = temp.path().join("dist");
    write_deck(&dist);
    let archive = temp.path().join("demo.slidevdeck");
    pack(&dist, &archive, None, false).unwrap();

    let cache = temp.path().join("cache");
    let first = extract_cached(&archive, &cache).unwrap();
    // A cache hit must serve the first extraction as-is: a resource that was
    // removed afterwards stays removed instead of being re-extracted.
    let asset = first.root.join("assets/index-abc.js");
    fs::remove_file(&asset).unwrap();
    let second = extract_cached(&archive, &cache).unwrap();

    assert_eq!(first.root, second.root);
    assert_eq!(first.title, second.title);
    assert_eq!(first.base, "/");
    assert!(first.root.join(".complete").is_file());
    assert!(!asset.exists(), "a cache hit must not re-extract the deck");
}

#[test]
fn suggests_output_next_to_project() {
    let temp = tempfile::tempdir().unwrap();
    let dist = temp.path().join("my-deck/dist");
    fs::create_dir_all(&dist).unwrap();
    let suggested = suggest_output(&dist);
    assert_eq!(
        suggested.file_name().unwrap().to_string_lossy(),
        format!("my-deck.{EXTENSION}")
    );
}

#[test]
fn prune_removes_only_leftovers() {
    let temp = tempfile::tempdir().unwrap();
    let cache = temp.path().join("cache");
    fs::create_dir_all(&cache).unwrap();

    let keep = [
        format!("v{FORMAT_VERSION}-current"),
        "unrelated".to_string(),
    ];
    let temp_dir = cache.join(".tmp-111-0");
    for dir in keep
        .iter()
        .map(|name| cache.join(name))
        .chain([temp_dir.clone()])
    {
        fs::create_dir_all(dir).unwrap();
    }
    let old_version = cache.join(format!("v{}-old", FORMAT_VERSION + 1));
    fs::create_dir_all(&old_version).unwrap();

    // Right now every directory is young: the temp directory may belong to an
    // extraction that is still running, so only the other version goes.
    let now = std::time::SystemTime::now();
    assert_eq!(prune(&cache, now, None), 1);
    assert!(!old_version.exists());
    assert!(temp_dir.is_dir(), "a young temp directory must survive");

    // Two hours later the same temp directory is a crash leftover.
    let later = now + 2 * std::time::Duration::from_secs(60 * 60);
    assert_eq!(prune(&cache, later, None), 1);
    assert!(!temp_dir.exists(), "an old temp directory must be removed");
    for name in &keep {
        assert!(cache.join(name).is_dir(), "{name} must survive");
    }
}

#[test]
fn prune_keeps_only_the_listed_decks() {
    let temp = tempfile::tempdir().unwrap();
    let cache = temp.path().join("cache");
    let listed = cache.join(format!("v{FORMAT_VERSION}-listed"));
    let unlisted = cache.join(format!("v{FORMAT_VERSION}-unlisted"));
    for dir in [&listed, &unlisted] {
        fs::create_dir_all(dir).unwrap();
    }
    let now = std::time::SystemTime::now();

    // Without a list, current decks are never touched.
    assert_eq!(prune(&cache, now, None), 0);
    assert!(unlisted.is_dir());

    // With a list, a deck not on it goes; one on it stays.
    let keep = ["listed".to_string()];
    assert_eq!(prune(&cache, now, Some(&keep)), 1);
    assert!(!unlisted.exists());
    assert!(listed.is_dir());

    // An empty list keeps nothing.
    assert_eq!(prune(&cache, now, Some(&[])), 1);
    assert!(!listed.exists());
}

#[test]
fn prune_tolerates_a_missing_cache() {
    let missing = Path::new("/nonexistent/cache");
    assert_eq!(prune(missing, std::time::SystemTime::now(), None), 0);
}

#[test]
fn output_extension_is_stable() {
    assert_eq!(EXTENSION, "slidevdeck");
}
