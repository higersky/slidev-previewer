//! Optional HTTP sharing server.
//!
//! Local preview stays portless (custom protocol). For watching a deck from a
//! phone or another machine, this module serves the extracted directory over
//! plain HTTP on the LAN. Access is gated by a random key embedded in the share
//! URL; the first request trades it for a session cookie so absolute asset URLs
//! keep working. Deck semantics (entry, history fallback, MIME, Range) come
//! from [`protocol`], the same implementation the custom protocol uses, so the
//! two transports cannot drift apart.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::State;
use axum::http::{header, HeaderMap, HeaderValue, Request, Response as HttpResponse, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::Router;
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::protocol::{self, Site};
use crate::settings::SettingsStore;

const COOKIE_NAME: &str = "slidev_share";

/// A running share server. Dropping it stops accepting connections.
pub struct RunningServer {
    pub port: u16,
    shutdown: Option<watch::Sender<bool>>,
    handle: Option<JoinHandle<()>>,
}

impl Drop for RunningServer {
    fn drop(&mut self) {
        // Fallback for callers that never await [`stop`]; the signal is
        // enough because nothing keeps polling the listener after the
        // accept task observes shutdown.
        if let Some(shutdown) = &self.shutdown {
            let _ = shutdown.send(true);
        }
    }
}

impl RunningServer {
    /// Stop accepting connections and wait until the port is released.
    /// `stop_share` and process exit both go through here.
    pub async fn stop(mut self) {
        // Signal graceful shutdown, then take the sender out so Drop sees
        // a stopped server.
        let shutdown = self.shutdown.take();
        if let Some(shutdown) = &shutdown {
            let _ = shutdown.send(true);
        }
        drop(shutdown);
        if let Some(handle) = self.handle.take() {
            let _ = handle.await;
        }
    }
}

/// Start serving `root` on `bind:port` (port 0 picks a free one).
///
/// `entry` is the deck's entry document; history routes fall back to it.
pub async fn start(
    bind: IpAddr,
    port: u16,
    root: PathBuf,
    base: String,
    entry: String,
    token: String,
    settings: Arc<SettingsStore>,
) -> std::io::Result<RunningServer> {
    let listener = tokio::net::TcpListener::bind(SocketAddr::new(bind, port)).await?;
    let port = listener.local_addr()?.port();
    let router = router(root, base, entry, token, settings);
    let (shutdown, mut signal) = watch::channel(false);
    let handle = tokio::spawn(async move {
        if let Err(error) = axum::serve(listener, router)
            .with_graceful_shutdown(async move {
                let _ = signal.wait_for(|stop| *stop).await;
            })
            .await
        {
            eprintln!(
                "{}",
                crate::i18n::f("preview.server.stopped", &[("error", &error.to_string())],)
            );
        }
    });
    Ok(RunningServer {
        port,
        shutdown: Some(shutdown),
        handle: Some(handle),
    })
}

fn router(
    root: PathBuf,
    base: String,
    entry: String,
    token: String,
    settings: Arc<SettingsStore>,
) -> Router {
    let site = Site { root, base, entry };
    Router::new()
        .fallback(move |request: Request<Body>| serve_deck(site.clone(), request, settings.clone()))
        .layer(middleware::from_fn_with_state(
            Guard {
                token: Arc::from(token),
            },
            authorize,
        ))
}

/// Serve one authorized request using the shared deck semantics.
async fn serve_deck(
    site: Site,
    request: Request<Body>,
    settings: Arc<SettingsStore>,
) -> Result<Response, std::convert::Infallible> {
    // A deck share serves files, never reads request bodies; drop it so the
    // shared implementation gets a plain request.
    let (parts, _body) = request.into_parts();
    let request = Request::from_parts(parts, Vec::new());
    let response = tokio::task::spawn_blocking(move || {
        let language = settings.language_override();
        protocol::serve_with_lang(&site, &request, language.as_deref())
    })
    .await
    .unwrap_or_else(|error| {
        let message = crate::i18n::f(
            "preview.serve.task_failed",
            &[("error", &error.to_string())],
        );
        HttpResponse::builder()
            .status(StatusCode::INTERNAL_SERVER_ERROR)
            .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
            .header(header::CONTENT_LENGTH, message.len())
            .body(std::borrow::Cow::Owned(message.into_bytes()))
            .unwrap()
    });
    let (parts, body) = response.into_parts();
    let body = match body {
        std::borrow::Cow::Borrowed(bytes) => Body::from(bytes),
        std::borrow::Cow::Owned(bytes) => Body::from(bytes),
    };
    Ok(Response::from_parts(parts, body))
}

#[derive(Clone)]
struct Guard {
    token: Arc<str>,
}

async fn authorize(
    State(guard): State<Guard>,
    request: Request<axum::body::Body>,
    next: Next,
) -> Response {
    let cookie_ok = has_cookie(request.headers(), &guard.token);
    let key_ok = query_key(request.uri().query()) == Some(guard.token.as_ref());
    if !cookie_ok && !key_ok {
        return (
            StatusCode::FORBIDDEN,
            crate::i18n::t("preview.share.forbidden"),
        )
            .into_response();
    }

    // Trade the key for a cookie and drop it from the address bar, so it is
    // not leaked through Referer headers or browser history.
    if key_ok && !cookie_ok {
        let mut response = Response::new(axum::body::Body::empty());
        *response.status_mut() = StatusCode::FOUND;
        let location = if request.uri().path().is_empty() {
            "/"
        } else {
            request.uri().path()
        };
        if let Ok(value) = HeaderValue::from_str(location) {
            response.headers_mut().insert(header::LOCATION, value);
        }
        set_share_cookie(&mut response, &guard.token);
        return response;
    }

    let mut response = next.run(request).await;
    response.headers_mut().insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response
}

fn set_share_cookie(response: &mut Response, token: &str) {
    if let Ok(value) = HeaderValue::from_str(&format!(
        "{COOKIE_NAME}={token}; Path=/; HttpOnly; SameSite=Lax"
    )) {
        response.headers_mut().insert(header::SET_COOKIE, value);
    }
}

fn has_cookie(headers: &HeaderMap, token: &str) -> bool {
    let expected = format!("{COOKIE_NAME}={token}");
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .any(|cookies| cookies.split(';').any(|cookie| cookie.trim() == expected))
}

fn query_key(query: Option<&str>) -> Option<&str> {
    query?.split('&').find_map(|pair| {
        let (key, value) = pair.split_once('=')?;
        (key == "key").then_some(value)
    })
}

/// Share URLs to show the user: LAN addresses first, loopback last.
pub fn share_urls(port: u16, token: &str) -> Vec<String> {
    let mut urls = Vec::new();
    if let Ok(interfaces) = if_addrs::get_if_addrs() {
        for interface in interfaces {
            let IpAddr::V4(address) = interface.ip() else {
                continue;
            };
            if address.is_loopback() || address.is_link_local() || address.is_unspecified() {
                continue;
            }
            urls.push(format!("http://{address}:{port}/?key={token}"));
        }
    }
    urls.sort();
    urls.dedup();
    urls.push(format!("http://127.0.0.1:{port}/?key={token}"));
    urls
}

/// Bind on every IPv4 interface.
pub fn wildcard() -> IpAddr {
    IpAddr::V4(Ipv4Addr::UNSPECIFIED)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    struct Reply {
        status: u16,
        headers: String,
        body: Vec<u8>,
    }

    async fn request(port: u16, path: &str, extra: &str) -> Reply {
        let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .expect("connect");
        let request =
            format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n{extra}\r\n");
        stream.write_all(request.as_bytes()).await.expect("write");
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).await.expect("read");
        let split = raw
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .expect("headers");
        let headers = String::from_utf8_lossy(&raw[..split]).to_string();
        let status = headers
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|code| code.parse().ok())
            .expect("status");
        Reply {
            status,
            headers,
            body: raw[split + 4..].to_vec(),
        }
    }

    fn fixture() -> tempfile::TempDir {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::write(
            root.join("index.html"),
            r#"<!doctype html><html lang="en"><body>deck-index</body></html>"#,
        )
        .unwrap();
        fs::create_dir_all(root.join("assets")).unwrap();
        fs::write(root.join("assets/slide.js"), "0123456789").unwrap();
        temp
    }

    async fn serve(temp: &tempfile::TempDir, base: &str) -> RunningServer {
        let settings = Arc::new(SettingsStore::empty());
        start(
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            0,
            temp.path().to_path_buf(),
            base.to_string(),
            "index.html".to_string(),
            "test-token".to_string(),
            settings,
        )
        .await
        .unwrap()
    }

    async fn serve_with_language(temp: &tempfile::TempDir, language: &str) -> RunningServer {
        let settings = Arc::new(SettingsStore::empty());
        settings
            .set_language_override(Some(language.to_string()))
            .unwrap();
        start(
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            0,
            temp.path().to_path_buf(),
            "/".to_string(),
            "index.html".to_string(),
            "test-token".to_string(),
            settings,
        )
        .await
        .unwrap()
    }

    async fn serve_with_entry(temp: &tempfile::TempDir, base: &str, entry: &str) -> RunningServer {
        let settings = Arc::new(SettingsStore::empty());
        start(
            IpAddr::V4(Ipv4Addr::LOCALHOST),
            0,
            temp.path().to_path_buf(),
            base.to_string(),
            entry.to_string(),
            "test-token".to_string(),
            settings,
        )
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn injects_configured_language() {
        let temp = fixture();
        let server = serve_with_language(&temp, "zh-CN").await;

        let index = request(server.port, "/", "Cookie: slidev_share=test-token\r\n").await;
        assert_eq!(index.status, 200);
        assert!(String::from_utf8_lossy(&index.body).contains(r#"lang="zh-CN""#));

        let deep = request(server.port, "/2", "Cookie: slidev_share=test-token\r\n").await;
        assert!(String::from_utf8_lossy(&deep.body).contains(r#"lang="zh-CN""#));

        let asset = request(
            server.port,
            "/assets/slide.js",
            "Cookie: slidev_share=test-token\r\n",
        )
        .await;
        assert_eq!(asset.body, b"0123456789");
    }

    #[tokio::test]
    async fn requires_the_share_key() {
        let temp = fixture();
        let server = serve(&temp, "/").await;

        let missing = request(server.port, "/", "").await;
        assert_eq!(missing.status, 403);

        let wrong = request(server.port, "/?key=nope", "").await;
        assert_eq!(wrong.status, 403);
    }

    #[tokio::test]
    async fn key_sets_cookie_and_unlocks_assets() {
        let temp = fixture();
        let server = serve(&temp, "/").await;

        let redirect = request(server.port, "/?key=test-token", "").await;
        assert_eq!(redirect.status, 302);
        assert!(redirect
            .headers
            .to_ascii_lowercase()
            .contains("set-cookie: slidev_share=test-token"));
        assert!(redirect
            .headers
            .to_ascii_lowercase()
            .contains("location: /"));

        let index = request(server.port, "/", "Cookie: slidev_share=test-token\r\n").await;
        assert_eq!(index.status, 200);
        assert!(String::from_utf8_lossy(&index.body).contains("deck-index"));

        let asset = request(
            server.port,
            "/assets/slide.js",
            "Cookie: slidev_share=test-token\r\n",
        )
        .await;
        assert_eq!(asset.status, 200);
        assert_eq!(asset.body, b"0123456789");
    }

    #[tokio::test]
    async fn supports_ranges_for_shared_media() {
        let temp = fixture();
        let server = serve(&temp, "/").await;
        let response = request(
            server.port,
            "/assets/slide.js",
            "Cookie: slidev_share=test-token\r\nRange: bytes=2-5\r\n",
        )
        .await;
        assert_eq!(response.status, 206, "{}", response.headers);
        assert_eq!(response.body, b"2345");
    }

    #[tokio::test]
    async fn history_routes_fall_back_to_index() {
        let temp = fixture();
        let server = serve(&temp, "/").await;
        let redirect = request(server.port, "/2?key=test-token", "").await;
        assert_eq!(redirect.status, 302);
        assert!(redirect
            .headers
            .to_ascii_lowercase()
            .contains("location: /2"));

        let response = request(server.port, "/2", "Cookie: slidev_share=test-token\r\n").await;
        assert_eq!(response.status, 200);
        assert!(String::from_utf8_lossy(&response.body).contains("deck-index"));
    }

    #[tokio::test]
    async fn missing_assets_are_not_replaced_by_html() {
        let temp = fixture();
        let server = serve(&temp, "/").await;
        let response = request(
            server.port,
            "/assets/missing.js",
            "Cookie: slidev_share=test-token\r\n",
        )
        .await;
        assert_eq!(response.status, 404);
    }

    #[tokio::test]
    async fn honors_a_manifest_entry_document() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::write(
            root.join("deck.html"),
            r#"<!doctype html><html lang="en"><body>custom-entry</body></html>"#,
        )
        .unwrap();
        let server = serve_with_entry(&temp, "/", "deck.html").await;
        let response = request(server.port, "/", "Cookie: slidev_share=test-token\r\n").await;
        assert_eq!(response.status, 200);
        assert!(String::from_utf8_lossy(&response.body).contains("custom-entry"));

        // History routes fall back to the same custom entry.
        let deep = request(server.port, "/2", "Cookie: slidev_share=test-token\r\n").await;
        assert_eq!(deep.status, 200);
        assert!(String::from_utf8_lossy(&deep.body).contains("custom-entry"));
    }

    #[tokio::test]
    async fn language_injection_targets_only_the_entry_document() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        fs::write(
            root.join("index.html"),
            r#"<!doctype html><html lang="en"><body>deck-index</body></html>"#,
        )
        .unwrap();
        fs::create_dir_all(root.join("assets")).unwrap();
        fs::write(
            root.join("assets/page.html"),
            r#"<html lang="en">raw-page</html>"#,
        )
        .unwrap();
        let server = serve_with_language(&temp, "zh-CN").await;

        let index = request(server.port, "/", "Cookie: slidev_share=test-token\r\n").await;
        assert!(String::from_utf8_lossy(&index.body).contains(r#"lang="zh-CN""#));

        let page = request(
            server.port,
            "/assets/page.html",
            "Cookie: slidev_share=test-token\r\n",
        )
        .await;
        assert_eq!(page.status, 200);
        assert!(!String::from_utf8_lossy(&page.body).contains(r#"lang="zh-CN""#));
    }

    #[tokio::test]
    async fn still_serves_a_build_base_prefix() {
        let temp = fixture();
        let server = serve(&temp, "/sub/").await;
        let response = request(
            server.port,
            "/sub/assets/slide.js",
            "Cookie: slidev_share=test-token\r\n",
        )
        .await;
        assert_eq!(response.status, 200);
        assert_eq!(response.body, b"0123456789");
    }

    #[tokio::test]
    async fn dropping_the_server_stops_listening() {
        let temp = fixture();
        let server = serve(&temp, "/").await;
        let port = server.port;

        // The listener accepts while the server is alive.
        let live = request(port, "/", "Cookie: slidev_share=test-token\r\n").await;
        assert_eq!(live.status, 200);

        // `stop_share` and application exit both go through `stop`, which
        // must release the port deterministically.
        server.stop().await;

        let refused = tokio::net::TcpStream::connect(("127.0.0.1", port)).await;
        assert!(refused.is_err(), "listener should be gone after drop");
    }
}
