//! Custom-protocol file serving.
//!
//! Decks are served from `slidev://localhost/` (Linux/macOS) or
//! `https://slidev.localhost/` (Windows) instead of a loopback HTTP server, so
//! the previewer never opens a TCP port. Each deck window is identified by its
//! webview label and gets its own site root.
//!
//! The handler implements just enough HTTP for a built SPA: correct MIME types,
//! history-route fallback to the entry document, and ranged responses for media.
//! The same semantics serve LAN shares over HTTP ([`server`]), so the two
//! transports cannot drift apart.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use percent_encoding::percent_decode_str;
use tauri::http::header;
use tauri::http::{Method, Request, Response, StatusCode};

use crate::document;
use crate::i18n::f;
use crate::settings::SettingsStore;

/// Maximum number of bytes returned by a single ranged response. Browsers keep
/// requesting the next range, so large videos stream without buffering the whole
/// file into memory.
pub const MAX_PARTIAL_BYTES: u64 = 8 * 1024 * 1024;

/// A deck extracted on disk, mounted at the root of its window's origin.
#[derive(Clone)]
pub struct Site {
    pub root: PathBuf,
    pub base: String,
    pub entry: String,
}

/// Webview label -> mounted site.
#[derive(Default)]
pub struct Registry {
    sites: Mutex<HashMap<String, Arc<Site>>>,
}

impl Registry {
    pub fn insert(&self, label: &str, site: Site) {
        self.sites
            .lock()
            .unwrap()
            .insert(label.to_string(), Arc::new(site));
    }

    pub fn remove(&self, label: &str) {
        self.sites.lock().unwrap().remove(label);
    }

    pub(crate) fn get(&self, label: &str) -> Option<Arc<Site>> {
        self.sites.lock().unwrap().get(label).cloned()
    }
}

pub fn handle(
    registry: &Registry,
    settings: &SettingsStore,
    label: &str,
    request: Request<Vec<u8>>,
) -> Response<std::borrow::Cow<'static, [u8]>> {
    let Some(site) = registry.get(label) else {
        return error_text(StatusCode::NOT_FOUND, "preview.serve.not_loaded", &[]);
    };
    let language = settings.language_override();
    serve_with_lang(&site, &request, language.as_deref())
}

/// Serve one request against `site`, applying `language` to the entry
/// document only. This is the shared serving implementation for both the
/// custom protocol and the LAN share server.
pub fn serve_with_lang(
    site: &Site,
    request: &Request<Vec<u8>>,
    language: Option<&str>,
) -> Response<std::borrow::Cow<'static, [u8]>> {
    let head = request.method() == Method::HEAD;
    if request.method() != Method::GET && !head {
        return error_text(
            StatusCode::METHOD_NOT_ALLOWED,
            "preview.serve.method_not_allowed",
            &[],
        );
    }

    let raw_path = request.uri().path();
    let target = match map_path(site, raw_path) {
        Ok(target) => target,
        Err(()) => return error_text(StatusCode::BAD_REQUEST, "preview.serve.invalid_path", &[]),
    };
    let entry_path = site.root.join(&site.entry);

    match fs::metadata(&target) {
        Ok(metadata) if metadata.is_file() => {
            let lang = if target == entry_path { language } else { None };
            respond_file(&target, request, head, lang)
        }
        Ok(metadata) if metadata.is_dir() => {
            let index = target.join(&site.entry);
            if index.is_file() {
                let lang = if index == entry_path { language } else { None };
                respond_file(&index, request, head, lang)
            } else {
                error_text(StatusCode::NOT_FOUND, "preview.serve.not_found", &[])
            }
        }
        Ok(_) => error_text(StatusCode::NOT_FOUND, "preview.serve.not_found", &[]),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            if wants_entry(raw_path) {
                let index = site.root.join(&site.entry);
                if index.is_file() {
                    return respond_file(&index, request, head, language);
                }
            }
            error_text(StatusCode::NOT_FOUND, "preview.serve.not_found", &[])
        }
        Err(_) => error_text(
            StatusCode::INTERNAL_SERVER_ERROR,
            "preview.serve.cannot_read",
            &[],
        ),
    }
}

/// Map a request path to a file under the site root, rejecting traversal.
fn map_path(site: &Site, raw_path: &str) -> Result<PathBuf, ()> {
    let decoded = percent_decode_str(raw_path).decode_utf8().map_err(|_| ())?;
    let mut path = decoded.as_ref();

    if site.base != "/" {
        let prefix = site.base.trim_end_matches('/');
        if path == prefix || path == site.base {
            path = "/";
        } else if let Some(rest) = path.strip_prefix(prefix) {
            if rest.starts_with('/') {
                path = rest;
            }
        }
    }

    let mut target = site.root.clone();
    for part in path.trim_start_matches('/').split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part == ".." || part.contains('\\') || part.contains('\0') || part.contains(':') {
            return Err(());
        }
        target.push(part);
    }
    Ok(target)
}

/// History routes look like `/2` or `/presenter/`; missing assets keep their
/// extension and must not silently become HTML.
pub fn wants_entry(raw_path: &str) -> bool {
    let last = raw_path.rsplit('/').next().unwrap_or_default();
    last.is_empty() || !last.contains('.')
}

fn respond_file(
    path: &Path,
    request: &Request<Vec<u8>>,
    head: bool,
    language: Option<&str>,
) -> Response<std::borrow::Cow<'static, [u8]>> {
    let metadata = match fs::metadata(path) {
        Ok(metadata) if metadata.is_file() => metadata,
        _ => return error_text(StatusCode::NOT_FOUND, "preview.serve.not_found", &[]),
    };
    let length = metadata.len();
    let content_type = content_type_for(path);
    let range = request
        .headers()
        .get(header::RANGE)
        .and_then(|value| value.to_str().ok());

    match parse_range(range, length) {
        ParsedRange::Full => {
            let body = if let Some(language) = language {
                let bytes = match fs::read(path) {
                    Ok(bytes) => bytes,
                    Err(_) => {
                        return error_text(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "preview.serve.cannot_read",
                            &[],
                        )
                    }
                };
                document::inject_lang_bytes(bytes, language)
            } else if head {
                Vec::new()
            } else {
                match fs::read(path) {
                    Ok(body) => body,
                    Err(_) => {
                        return error_text(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "preview.serve.cannot_read",
                            &[],
                        )
                    }
                }
            };
            let length = if language.is_some() {
                body.len() as u64
            } else {
                metadata.len()
            };
            let mut body = body;
            if head {
                body.clear();
            }
            base_response(StatusCode::OK, &content_type, length, head)
                .body(body.into())
                .unwrap()
        }
        ParsedRange::Partial(start, end) => {
            let length = end - start + 1;
            let body = if head {
                Vec::new()
            } else {
                match read_range(path, start, length) {
                    Ok(body) => body,
                    Err(_) => {
                        return error_text(
                            StatusCode::INTERNAL_SERVER_ERROR,
                            "preview.serve.cannot_read",
                            &[],
                        )
                    }
                }
            };
            base_response(StatusCode::PARTIAL_CONTENT, &content_type, length, head)
                .header(
                    header::CONTENT_RANGE,
                    format!("bytes {start}-{end}/{}", metadata.len()),
                )
                .body(body.into())
                .unwrap()
        }
        ParsedRange::Unsatisfiable => Response::builder()
            .status(StatusCode::RANGE_NOT_SATISFIABLE)
            .header(header::CONTENT_RANGE, format!("bytes */{}", metadata.len()))
            .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
            .header(header::CONTENT_LENGTH, 0)
            .body(std::borrow::Cow::Borrowed(&[][..]))
            .unwrap(),
    }
}

fn base_response(
    status: StatusCode,
    content_type: &str,
    length: u64,
    _head: bool,
) -> tauri::http::response::Builder {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CONTENT_LENGTH, length)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CACHE_CONTROL, "no-store")
}

pub(crate) fn content_type_for(path: &Path) -> String {
    if path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("html"))
    {
        return "text/html; charset=utf-8".to_string();
    }
    mime_guess::from_path(path)
        .first_or_octet_stream()
        .essence_str()
        .to_string()
}

fn read_range(path: &Path, start: u64, length: u64) -> std::io::Result<Vec<u8>> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(start))?;
    let mut buffer = vec![0u8; length as usize];
    file.read_exact(&mut buffer)?;
    Ok(buffer)
}

pub(crate) enum ParsedRange {
    Full,
    Partial(u64, u64),
    Unsatisfiable,
}

pub(crate) fn parse_range(value: Option<&str>, length: u64) -> ParsedRange {
    let Some(value) = value else {
        return ParsedRange::Full;
    };
    let Some(spec) = value.strip_prefix("bytes=") else {
        return ParsedRange::Full;
    };
    if spec.contains(',') {
        return ParsedRange::Full;
    }
    let Some((start, end)) = spec.split_once('-') else {
        return ParsedRange::Full;
    };
    if length == 0 {
        return ParsedRange::Unsatisfiable;
    }

    let start = start.trim();
    let end = end.trim();
    let (start, end) = if start.is_empty() {
        let Ok(suffix) = end.parse::<u64>() else {
            return ParsedRange::Full;
        };
        if suffix == 0 {
            return ParsedRange::Unsatisfiable;
        }
        let suffix = suffix.min(length);
        (length - suffix, length - 1)
    } else {
        let Ok(start) = start.parse::<u64>() else {
            return ParsedRange::Full;
        };
        if start >= length {
            return ParsedRange::Unsatisfiable;
        }
        let end = if end.is_empty() {
            length - 1
        } else {
            match end.parse::<u64>() {
                Ok(end) => end.min(length - 1),
                Err(_) => return ParsedRange::Full,
            }
        };
        if end < start {
            return ParsedRange::Unsatisfiable;
        }
        (start, end)
    };

    let capped_end = end.min(start + MAX_PARTIAL_BYTES - 1);
    ParsedRange::Partial(start, capped_end)
}

/// A localized plain-text error response.
fn error_text(
    status: StatusCode,
    key: &'static str,
    args: &[(&str, &str)],
) -> Response<std::borrow::Cow<'static, [u8]>> {
    let message = f(key, args);
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .header(header::CONTENT_LENGTH, message.len())
        .header(header::CACHE_CONTROL, "no-store")
        .body(std::borrow::Cow::Owned(message.into_bytes()))
        .unwrap()
}

#[cfg(test)]
fn serve(site: &Site, request: &Request<Vec<u8>>) -> Response<std::borrow::Cow<'static, [u8]>> {
    serve_with_lang(site, request, None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tauri::http::Request;

    fn fixture() -> (tempfile::TempDir, Site) {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().to_path_buf();
        fs::write(
            root.join("index.html"),
            r#"<!doctype html><html lang="en"><body>deck-index</body></html>"#,
        )
        .unwrap();
        fs::create_dir_all(root.join("assets")).unwrap();
        fs::write(root.join("assets/slide.js"), "0123456789").unwrap();
        let site = Site {
            root,
            base: "/".to_string(),
            entry: "index.html".to_string(),
        };
        (temp, site)
    }

    fn get(uri: &str) -> Request<Vec<u8>> {
        Request::builder()
            .method("GET")
            .uri(uri)
            .body(Vec::new())
            .unwrap()
    }

    fn get_range(uri: &str, range: &str) -> Request<Vec<u8>> {
        Request::builder()
            .method("GET")
            .uri(uri)
            .header(header::RANGE, range)
            .body(Vec::new())
            .unwrap()
    }

    fn body_string(response: &Response<std::borrow::Cow<'static, [u8]>>) -> String {
        String::from_utf8_lossy(response.body()).to_string()
    }

    #[test]
    fn serves_index_at_root() {
        let (_temp, site) = fixture();
        let response = serve(&site, &get("slidev://localhost/"));
        assert_eq!(response.status(), StatusCode::OK);
        assert!(body_string(&response).contains("deck-index"));
        assert_eq!(
            response.headers().get(header::CONTENT_TYPE).unwrap(),
            "text/html; charset=utf-8"
        );
    }

    #[test]
    fn serves_assets_with_mime() {
        let (_temp, site) = fixture();
        let response = serve(&site, &get("slidev://localhost/assets/slide.js"));
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(&response.body()[..], b"0123456789");
        let mime = response
            .headers()
            .get(header::CONTENT_TYPE)
            .unwrap()
            .to_str()
            .unwrap();
        assert!(mime.contains("javascript"), "{mime}");
    }

    #[test]
    fn history_routes_fall_back_to_entry() {
        let (_temp, site) = fixture();
        for path in ["/2", "/presenter/", "/overview/"] {
            let response = serve(&site, &get(&format!("slidev://localhost{path}")));
            assert_eq!(response.status(), StatusCode::OK, "{path}");
            assert!(body_string(&response).contains("deck-index"), "{path}");
        }
    }

    #[test]
    fn injects_language_into_the_entry_document_only() {
        let (_temp, site) = fixture();

        let index = serve_with_lang(&site, &get("slidev://localhost/"), Some("zh-CN"));
        assert_eq!(index.status(), StatusCode::OK);
        assert!(body_string(&index).contains(r#"lang="zh-CN""#));

        let deep = serve_with_lang(&site, &get("slidev://localhost/2"), Some("zh-CN"));
        assert!(body_string(&deep).contains(r#"lang="zh-CN""#));

        let asset = serve_with_lang(
            &site,
            &get("slidev://localhost/assets/slide.js"),
            Some("zh-CN"),
        );
        assert_eq!(&asset.body()[..], b"0123456789");
    }

    #[test]
    fn handler_reads_language_from_settings() {
        let (_temp, site) = fixture();
        let registry = Registry::default();
        registry.insert(
            "deck",
            Site {
                root: site.root,
                base: site.base,
                entry: site.entry,
            },
        );
        let settings = SettingsStore::empty();
        settings
            .set_language_override(Some("zh-CN".to_string()))
            .unwrap();

        let response = handle(&registry, &settings, "deck", get("slidev://localhost/"));
        assert!(body_string(&response).contains(r#"lang="zh-CN""#));
    }

    #[test]
    fn missing_assets_are_not_replaced_by_html() {
        let (_temp, site) = fixture();
        let response = serve(&site, &get("slidev://localhost/assets/missing.js"));
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[test]
    fn supports_range_requests() {
        let (_temp, site) = fixture();
        let response = serve(
            &site,
            &get_range("slidev://localhost/assets/slide.js", "bytes=2-5"),
        );
        assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(&response.body()[..], b"2345");
        assert_eq!(
            response.headers().get(header::CONTENT_RANGE).unwrap(),
            "bytes 2-5/10"
        );
    }

    #[test]
    fn open_ended_ranges_are_capped() {
        let (temp, mut site) = fixture();
        let payload = vec![7u8; (MAX_PARTIAL_BYTES + 1024) as usize];
        fs::write(temp.path().join("assets/big.mp4"), &payload).unwrap();
        site.root = temp.path().to_path_buf();

        let response = serve(
            &site,
            &get_range("slidev://localhost/assets/big.mp4", "bytes=0-"),
        );
        assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(response.body().len() as u64, MAX_PARTIAL_BYTES);
        assert_eq!(
            response
                .headers()
                .get(header::CONTENT_RANGE)
                .unwrap()
                .to_str()
                .unwrap(),
            format!("bytes 0-{}/{}", MAX_PARTIAL_BYTES - 1, payload.len())
        );
    }

    #[test]
    fn unsatisfiable_range_returns_416() {
        let (_temp, site) = fixture();
        let response = serve(
            &site,
            &get_range("slidev://localhost/assets/slide.js", "bytes=99-"),
        );
        assert_eq!(response.status(), StatusCode::RANGE_NOT_SATISFIABLE);
        assert_eq!(
            response.headers().get(header::CONTENT_RANGE).unwrap(),
            "bytes */10"
        );
    }

    #[test]
    fn rejects_traversal() {
        let (temp, site) = fixture();
        fs::write(temp.path().join("secret.txt"), "secret").unwrap();

        for uri in [
            "slidev://localhost/%2e%2e/secret.txt",
            "slidev://localhost/assets/%2e%2e/%2e%2e/secret.txt",
            "slidev://localhost/assets/..%5csecret.txt",
        ] {
            let response = serve(&site, &get(uri));
            assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{uri}");
            assert!(!body_string(&response).contains("secret"));
        }
    }

    #[test]
    fn mounts_base_prefix() {
        let (temp, mut site) = fixture();
        site.base = "/sub/".to_string();
        site.root = temp.path().to_path_buf();

        let asset = serve(&site, &get("slidev://localhost/sub/assets/slide.js"));
        assert_eq!(asset.status(), StatusCode::OK);
        let index = serve(&site, &get("slidev://localhost/sub/"));
        assert_eq!(index.status(), StatusCode::OK);
        assert!(body_string(&index).contains("deck-index"));
    }

    #[test]
    fn head_has_no_body_but_reports_length() {
        let (_temp, site) = fixture();
        let request = Request::builder()
            .method("HEAD")
            .uri("slidev://localhost/assets/slide.js")
            .body(Vec::new())
            .unwrap();
        let response = serve(&site, &request);
        assert_eq!(response.status(), StatusCode::OK);
        assert!(response.body().is_empty());
        assert_eq!(
            response.headers().get(header::CONTENT_LENGTH).unwrap(),
            "10"
        );
    }

    #[test]
    fn rejects_post() {
        let (_temp, site) = fixture();
        let request = Request::builder()
            .method("POST")
            .uri("slidev://localhost/")
            .body(Vec::new())
            .unwrap();
        assert_eq!(
            serve(&site, &request).status(),
            StatusCode::METHOD_NOT_ALLOWED
        );
    }
}
