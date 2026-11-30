#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod association;
mod document;
mod i18n;
mod packflow;
mod protocol;
mod recents;
mod scaffold;
mod server;
mod settings;
mod windows;

use std::collections::BTreeMap;
use std::collections::HashMap;
use std::fs;
use std::io::{self, Read, Seek};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri::{AppHandle, Manager, State, WebviewUrl, WebviewWindowBuilder, WindowEvent};
use tauri_plugin_dialog::DialogExt;
use uuid::Uuid;

use i18n::{f, t};
use settings::SettingsStore;
use slidev_pack_core::EXTENSION;

const DECK_SCRIPT: &str = include_str!("../../../src/deck.js");

struct AppState {
    cache_root: PathBuf,
    /// The portable mode's temp directory. Holding it keeps it alive for
    /// the life of the process. It is removed on `RunEvent::Exit` where
    /// possible; what that cannot remove (see `sweep_stale_sessions`) is
    /// reclaimed by the next portable launch.
    _scratch: Option<Arc<tempfile::TempDir>>,
    /// Open deck windows and their mounted sites.
    windows: Arc<windows::Manager>,
    /// Recently opened decks.
    recents: recents::RecentStore,
    /// Deck archive -> LAN share server.
    shares: Mutex<HashMap<PathBuf, ShareSession>>,
    settings: Arc<SettingsStore>,
    /// Whether the main window got a compositor backdrop (Windows 11 Mica).
    backdrop: bool,
    session: Session,
}

/// How the process was started, which decides what happens around deck
/// windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Session {
    /// The library is the home screen.
    Library,
    /// Launched with a deck path (file association/drag target); keep the
    /// library hidden until that deck window is closed.
    Deck,
    /// A bundled exe: no library, nothing persisted, cache in a temp dir.
    /// The process ends with the last deck window.
    Portable,
}

struct ShareSession {
    title: String,
    urls: Vec<String>,
    server: server::RunningServer,
}

impl ShareSession {
    /// Stop the share listener and wait until its port is released.
    async fn stop_server(self) {
        self.server.stop().await;
    }
}

#[derive(Debug, Serialize)]
struct BundleResult {
    output: String,
    title: Option<String>,
    /// Size of the produced executable.
    bundle_bytes: u64,
}

#[derive(Debug, Serialize)]
struct AppInfo {
    version: String,
    extension: String,
    cache_root: String,
    backdrop: bool,
    custom_chrome: bool,
    launch_deck: bool,
    messages: BTreeMap<String, String>,
}

#[derive(Debug, Serialize)]
struct SettingsView {
    language_override: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct ShareView {
    path: String,
    title: String,
    urls: Vec<String>,
}

impl AppState {
    fn new(
        cache_root: PathBuf,
        scratch: Option<Arc<tempfile::TempDir>>,
        recents: recents::RecentStore,
        windows: Arc<windows::Manager>,
        settings: Arc<SettingsStore>,
        backdrop: bool,
        session: Session,
    ) -> Self {
        Self {
            cache_root,
            _scratch: scratch,
            windows,
            recents,
            shares: Mutex::new(HashMap::new()),
            settings,
            backdrop,
            session,
        }
    }
}

#[tauri::command]
fn app_info(state: State<'_, AppState>) -> AppInfo {
    AppInfo {
        version: env!("CARGO_PKG_VERSION").to_string(),
        extension: EXTENSION.to_string(),
        cache_root: state.cache_root.display().to_string(),
        backdrop: state.backdrop,
        custom_chrome: cfg!(windows),
        launch_deck: state.session == Session::Deck,
        messages: i18n::ui_messages(),
    }
}

#[tauri::command]
fn list_recents(state: State<'_, AppState>) -> Vec<recents::RecentView> {
    state.recents.views()
}

#[tauri::command]
fn remove_recent(state: State<'_, AppState>, path: String) {
    state.recents.remove(&path);
}

#[tauri::command]
fn remove_missing_recents(state: State<'_, AppState>) -> usize {
    state.recents.remove_missing()
}

#[tauri::command]
async fn detect_scaffold_managers() -> Vec<scaffold::ScaffoldManager> {
    tauri::async_runtime::spawn_blocking(scaffold::detect)
        .await
        .unwrap_or_default()
}

/// Kill the running build, if any. The dialog calls this when it is closed
/// mid-build so a dismissed pack does not keep writing to `dist`.
#[tauri::command]
fn cancel_pack() {
    packflow::cancel();
}

/// What kind of Slidev directory `path` is, for the pack dialog.
#[tauri::command]
async fn detect_source(path: String) -> Result<packflow::Source, packflow::NotSlidev> {
    tauri::async_runtime::spawn_blocking(move || packflow::detect(Path::new(&path)))
        .await
        .map_err(|error| packflow::NotSlidev {
            path: format!("internal error: {error}"),
        })?
}

/// Outcome of [`pack_source`]: either a `.slidevdeck` or a portable `.exe`.
#[derive(Debug, Serialize)]
struct PackOutcome {
    output: String,
    title: Option<String>,
    is_exe: bool,
    /// Deck size for a `.slidevdeck`; executable size for an `.exe`.
    archive_bytes: u64,
    files: u64,
    bytes: u64,
}

/// Build (when `source` is a project) and pack into `output`, whose
/// extension decides `.slidevdeck` vs `.exe`. Build output is emitted as
/// `pack-build-line` events while the build runs.
#[tauri::command]
async fn pack_source(
    app: AppHandle,
    source: packflow::Source,
    output: String,
) -> Result<PackOutcome, String> {
    use tauri::Emitter;
    let output = PathBuf::from(output);
    let is_exe = output
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("exe"));
    let viewer = std::env::current_exe().ok();

    tauri::async_runtime::spawn_blocking(move || {
        let dist = match &source {
            packflow::Source::Dist { path } => PathBuf::from(path),
            packflow::Source::Project {
                path,
                manager,
                dist,
                ..
            } => {
                let app = app.clone();
                packflow::build(Path::new(path), manager, Path::new(dist), move |line| {
                    let _ = app.emit("pack-build-line", &line);
                })?;
                PathBuf::from(dist)
            }
        };
        if is_exe {
            let viewer = viewer.ok_or_else(|| t("preview.error.bundle_viewer").to_string())?;
            // `bundle` takes a `.slidevdeck`: pack to a temp file first.
            let temp = tempfile::NamedTempFile::new()
                .map_err(|error| error.to_string())?
                .into_temp_path();
            let deck = pack_to(&dist, temp.to_path_buf())?;
            let summary = slidev_pack_core::bundle(&viewer, &deck.output, &output, true)
                .map_err(|error| error.to_string())?;
            Ok(PackOutcome {
                output: display_path(&summary.output),
                title: summary.title,
                is_exe: true,
                archive_bytes: summary.bundle_bytes,
                files: 0,
                bytes: 0,
            })
        } else {
            let summary = pack_to(&dist, output)?;
            Ok(PackOutcome {
                output: display_path(&summary.output),
                title: summary.title,
                is_exe: false,
                archive_bytes: summary.archive_bytes,
                files: summary.files,
                bytes: summary.bytes,
            })
        }
    })
    .await
    .map_err(|error| error.to_string())?
}

fn pack_to(dist: &Path, output: PathBuf) -> Result<slidev_pack_core::PackSummary, String> {
    slidev_pack_core::pack(dist, &output, None, true).map_err(|error| error.to_string())
}

/// Save dialog for [`pack_source`]: a `.slidevdeck` or a portable `.exe`
/// next to the source, with the extension applied. `None` = cancelled.
#[tauri::command]
async fn pick_pack_output(
    app: AppHandle,
    source: packflow::Source,
    exe: bool,
) -> Result<Option<String>, String> {
    let dist = match &source {
        packflow::Source::Dist { path } => PathBuf::from(path),
        packflow::Source::Project { dist, .. } => PathBuf::from(dist),
    };
    let suggested = if exe {
        bundle_output(&slidev_pack_core::suggest_output(&dist))
    } else {
        slidev_pack_core::suggest_output(&dist)
    };
    let (title, filter, extension) = if exe {
        (
            t("preview.dialog.save_bundle_title"),
            t("preview.dialog.exe_filter"),
            "exe",
        )
    } else {
        (
            t("preview.dialog.save_title"),
            t("preview.dialog.filter"),
            EXTENSION,
        )
    };
    Ok(pick_save_path(&app, title, &suggested, filter, extension)
        .await
        .map(|path| {
            let path = ensure_extension(path, extension);
            display_path(&path)
        }))
}

#[tauri::command]
fn start_scaffold(manager: String, name: String, workdir: String) -> Result<(), String> {
    scaffold::launch(&manager, &name, std::path::Path::new(&workdir))
}

#[tauri::command]
async fn pick_project_dir(app: AppHandle) -> Option<String> {
    pick_folder(&app, t("preview.dialog.choose_project_dir"))
        .await
        .map(|path| display_path(&path))
}

#[tauri::command]
fn settings_state(state: State<'_, AppState>) -> SettingsView {
    SettingsView {
        language_override: state.settings.language_override(),
    }
}

#[tauri::command]
async fn association_state() -> Result<association::Status, String> {
    background(association::status).await
}

#[tauri::command]
async fn set_language_override(app: AppHandle, value: Option<String>) -> Result<(), String> {
    let settings = app.state::<AppState>().settings.clone();
    let saved = background(move || settings.set_language_override(value)).await?;
    saved?;
    reload_decks(&app);
    Ok(())
}

#[tauri::command]
async fn set_file_association(enabled: bool) -> Result<association::Status, String> {
    background(move || association::set_enabled(enabled)).await?
}

/// Run filesystem, registry, and process work on the blocking pool so the
/// window thread keeps painting.
async fn background<T, F>(task: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(task)
        .await
        .map_err(|error| {
            f(
                "preview.error.background_task",
                &[("error", &error.to_string())],
            )
        })
}

fn reload_decks(app: &AppHandle) {
    let state = app.state::<AppState>();
    for label in state.windows.labels() {
        if let Some(window) = app.get_webview_window(&label) {
            let _ = window.reload();
        }
    }
}

#[tauri::command]
fn list_shares(state: State<'_, AppState>) -> Vec<ShareView> {
    let mut views: Vec<ShareView> = state
        .shares
        .lock()
        .unwrap()
        .iter()
        .map(|(path, session)| ShareView {
            path: display_path(path),
            title: session.title.clone(),
            urls: session.urls.clone(),
        })
        .collect();
    views.sort_by(|a, b| a.title.cmp(&b.title));
    views
}

#[tauri::command]
async fn stop_share(app: AppHandle, path: String) -> bool {
    stop_share_impl(&app, path).await
}

async fn stop_share_impl(app: &AppHandle, path: String) -> bool {
    // Take the session out under the lock, then await the listener's
    // release outside it; a dropped session only signals shutdown.
    let session = {
        let state = app.state::<AppState>();
        let mut shares = state.shares.lock().unwrap();
        shares
            .keys()
            .find(|key| display_path(key) == path)
            .cloned()
            .and_then(|key| shares.remove(&key))
    };
    if let Some(session) = session {
        session.stop_server().await;
        return true;
    }
    false
}

#[tauri::command]
async fn share_deck(app: AppHandle, path: String) -> Result<ShareView, String> {
    share_deck_impl(&app, path).await
}

async fn share_deck_impl(app: &AppHandle, path: String) -> Result<ShareView, String> {
    let canonical = canonical_deck(&PathBuf::from(path), "preview.error.share_open")?;

    // Fast path: an already-shared deck returns without re-hashing the
    // archive. The in-lock recheck below still decides single-flight.
    if let Some(session) = app
        .state::<AppState>()
        .shares
        .lock()
        .unwrap()
        .get(&canonical)
    {
        return Ok(ShareView {
            path: display_path(&canonical),
            title: session.title.clone(),
            urls: session.urls.clone(),
        });
    }

    let cached = extract_deck(app, &canonical).await?;

    let token = Uuid::new_v4().simple().to_string();
    let settings = app.state::<AppState>().settings.clone();
    let running = server::start(
        server::wildcard(),
        0,
        cached.root,
        cached.base,
        cached.entry,
        token.clone(),
        settings,
    )
    .await
    .map_err(|error| {
        f(
            "preview.error.share_start",
            &[("error", &error.to_string())],
        )
    })?;
    let urls = server::share_urls(running.port, &token);
    let view = ShareView {
        path: display_path(&canonical),
        title: cached.title.clone(),
        urls: urls.clone(),
    };

    {
        let state = app.state::<AppState>();
        let mut shares = state.shares.lock().unwrap();
        // Single-flight per canonical path: a concurrent duplicate share
        // drops its listener and reuses the first server's URLs.
        if let Some(session) = shares.get(&canonical) {
            drop(running);
            return Ok(ShareView {
                path: display_path(&canonical),
                title: session.title.clone(),
                urls: session.urls.clone(),
            });
        }
        shares.insert(
            canonical,
            ShareSession {
                title: cached.title,
                urls,
                server: running,
            },
        );
    }

    Ok(view)
}

#[tauri::command]
async fn open_deck(app: AppHandle, path: String) -> Result<(), String> {
    open_deck_window(app, PathBuf::from(path), windows::Mode::Deck).await?;
    Ok(())
}

#[tauri::command]
async fn open_presenter(app: AppHandle, path: String) -> Result<(), String> {
    open_deck_window(app, PathBuf::from(path), windows::Mode::Presenter).await?;
    Ok(())
}

#[tauri::command]
async fn open_presenter_for_window(
    app: AppHandle,
    window: tauri::WebviewWindow,
) -> Result<(), String> {
    let label = window.label();
    let Some((path, mode)) = app.state::<AppState>().windows.archive_for(label) else {
        return Err(t("preview.error.not_deck_window").to_string());
    };
    if mode != windows::Mode::Deck {
        return Err(t("preview.error.not_deck_window").to_string());
    }
    open_deck_window(app, path, windows::Mode::Presenter).await?;
    Ok(())
}

#[tauri::command]
async fn open_deck_dialog(app: AppHandle) -> Result<Option<String>, String> {
    let Some(path) = pick_deck_file(&app).await else {
        return Ok(None);
    };
    open_deck_window(app, path.clone(), windows::Mode::Deck).await?;
    Ok(Some(path.display().to_string()))
}

/// Merge a deck into a copy of this executable: one `.exe` that opens the
/// deck on a machine with no previewer installed.
#[tauri::command]
async fn bundle_deck_flow(app: AppHandle, path: String) -> Result<Option<BundleResult>, String> {
    let canonical = canonical_deck(&PathBuf::from(path), "preview.error.open")?;
    let Some(viewer) = std::env::current_exe().ok() else {
        return Err(t("preview.error.bundle_viewer").to_string());
    };
    let suggested = bundle_output(&canonical);
    let Some(output) = pick_save_path(
        &app,
        t("preview.dialog.save_bundle_title"),
        &suggested,
        t("preview.dialog.exe_filter"),
        "exe",
    )
    .await
    else {
        return Ok(None);
    };
    let output = ensure_extension(output, "exe");

    let summary = tauri::async_runtime::spawn_blocking(move || {
        slidev_pack_core::bundle(&viewer, &canonical, &output, true)
    })
    .await
    .map_err(|error| {
        f(
            "preview.error.bundle_task",
            &[("error", &error.to_string())],
        )
    })?
    .map_err(|error| f("preview.error.bundle", &[("error", &error.to_string())]))?;

    Ok(Some(BundleResult {
        output: display_path(&summary.output),
        title: summary.title,
        bundle_bytes: summary.bundle_bytes,
    }))
}

/// `<deck>.exe` next to the deck.
fn bundle_output(deck: &Path) -> PathBuf {
    let mut output = deck.to_path_buf();
    output.set_extension("exe");
    output
}

fn canonical_deck(path: &Path, open_error_key: &'static str) -> Result<PathBuf, String> {
    let canonical = path.canonicalize().map_err(|error| {
        f(
            open_error_key,
            &[
                ("path", &path.display().to_string()),
                ("error", &error.to_string()),
            ],
        )
    })?;
    if !canonical.is_file() {
        return Err(f(
            "preview.error.not_file",
            &[("path", &canonical.display().to_string())],
        ));
    }
    Ok(canonical)
}

async fn extract_deck(
    app: &AppHandle,
    canonical: &Path,
) -> Result<slidev_pack_core::CachedDeck, String> {
    let cache_root = app.state::<AppState>().cache_root.clone();
    let archive = canonical.to_path_buf();
    tauri::async_runtime::spawn_blocking(move || {
        slidev_pack_core::extract_cached(&archive, &cache_root)
    })
    .await
    .map_err(|error| {
        f(
            "preview.error.extract_task",
            &[("error", &error.to_string())],
        )
    })?
    .map_err(|error| f("preview.error.extract", &[("error", &error.to_string())]))
}

fn deck_size(canonical: &Path) -> u64 {
    fs::metadata(canonical)
        .map(|metadata| metadata.len())
        .unwrap_or(0)
}

/// Open (or focus) a window showing `path` in the given mode. Deck and
/// presenter windows share one flow; only the route, title, and injected
/// script differ.
async fn open_deck_window(
    app: AppHandle,
    path: PathBuf,
    mode: windows::Mode,
) -> Result<String, String> {
    let canonical = canonical_deck(&path, "preview.error.open")?;

    let windows = app.state::<AppState>().windows.clone();

    if let Some(label) = windows.find(&canonical, mode) {
        if let Some(window) = app.get_webview_window(&label) {
            let _ = window.show();
            let _ = window.set_focus();
            return Ok(label);
        }
        windows.forget(&canonical, mode);
    }

    let cached = extract_deck(&app, &canonical).await?;

    let deck_title = cached.title.clone();
    let (title, route, inject_button) = match mode {
        windows::Mode::Deck => (deck_title.clone(), cached.base.clone(), true),
        windows::Mode::Presenter => (
            f("preview.presenter_window_title", &[("title", &deck_title)]),
            format!("{}presenter/", cached.base),
            false,
        ),
    };
    let url = deck_url(&route)?;
    let label = windows.next_label();
    windows.mount(
        &label,
        protocol::Site {
            root: cached.root,
            base: cached.base,
            entry: cached.entry,
        },
    );
    if let Err(error) = create_deck_window(&app, &label, &title, url, inject_button) {
        windows.detach(&label);
        return Err(error);
    }

    windows.bind(&label, canonical.clone(), mode);
    let size = deck_size(&canonical);
    let hash = cached.hash.clone();
    {
        let state = app.state::<AppState>();
        state
            .recents
            .record(display_path(&canonical), &deck_title, size, &hash);
    }
    watch_window(app.clone(), label.clone());
    Ok(label)
}

/// A window destroyed before Tauri attaches its listeners can leave a stale
/// mapping with no way to observe the close. Re-check once and fall back to
/// the library if it is already gone.
fn watch_window(app: AppHandle, label: String) {
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        if app.get_webview_window(&label).is_none() {
            if let Some(state) = app.try_state::<AppState>() {
                state.windows.detach(&label);
                if matches!(state.session, Session::Deck | Session::Portable)
                    && state.windows.is_idle()
                {
                    reveal_library(&app);
                }
            }
        }
    });
}

fn create_deck_window(
    app: &AppHandle,
    label: &str,
    title: &str,
    url: tauri::Url,
    inject_presenter_button: bool,
) -> Result<(), String> {
    let (tx, rx) = std::sync::mpsc::channel();
    let app_for_main = app.clone();
    let label = label.to_string();
    let title = title.to_string();

    app.run_on_main_thread(move || {
        let builder =
            WebviewWindowBuilder::new(&app_for_main, &label, WebviewUrl::CustomProtocol(url))
                .title(&title)
                .inner_size(1280.0, 800.0)
                .min_inner_size(640.0, 480.0);
        // A portable exe keeps its WebView2 profile (tens of MB, otherwise
        // under %LOCALAPPDATA%) in the session's temp directory too.
        let builder = match app_for_main.try_state::<AppState>().and_then(|state| {
            state
                ._scratch
                .as_ref()
                .map(|scratch| scratch.path().join("webview"))
        }) {
            Some(directory) => builder.data_directory(directory),
            None => builder,
        };
        let builder = if inject_presenter_button {
            builder.initialization_script(DECK_SCRIPT)
        } else {
            builder
        };
        #[cfg(any(target_os = "windows", target_os = "android"))]
        let builder = builder.use_https_scheme(true);
        let result = builder.build().map(|_| ());
        let _ = tx.send(result);
    })
    .map_err(|error| {
        f(
            "preview.error.window_create",
            &[("error", &error.to_string())],
        )
    })?;

    rx.recv_timeout(std::time::Duration::from_secs(15))
        .map_err(|_| t("preview.error.window_timeout").to_string())?
        .map_err(|error| {
            f(
                "preview.error.window_create",
                &[("error", &error.to_string())],
            )
        })
}

/// Paint the main window's backdrop with the system material when available.
/// The window is transparent, so the page opts into translucent surfaces only
/// when this succeeds; otherwise it falls back to an opaque background.
#[cfg(windows)]
fn apply_backdrop(window: &tauri::WebviewWindow) -> bool {
    window_vibrancy::apply_mica(window, None).is_ok()
}

#[cfg(not(windows))]
fn apply_backdrop(_window: &tauri::WebviewWindow) -> bool {
    false
}

/// Origin the custom protocol is exposed on for each platform.
fn deck_url(base: &str) -> Result<tauri::Url, String> {
    #[cfg(any(target_os = "windows", target_os = "android"))]
    let raw = format!("https://slidev.localhost{base}");
    #[cfg(not(any(target_os = "windows", target_os = "android")))]
    let raw = format!("slidev://localhost{base}");
    tauri::Url::parse(&raw).map_err(|error| {
        f(
            "preview.error.invalid_url",
            &[("error", &error.to_string())],
        )
    })
}

fn spawn_open(app: AppHandle, path: PathBuf) {
    tauri::async_runtime::spawn(async move {
        if let Err(error) = open_deck_window(app.clone(), path, windows::Mode::Deck).await {
            report(&app, error);
            reveal_library(&app);
        }
    });
}

fn handle_second_instance(app: &AppHandle, argv: Vec<String>, cwd: String) {
    if let Some(path) = deck_argument(&argv, &cwd) {
        spawn_open(app.clone(), path);
        return;
    }
    reveal_library(app);
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.set_focus();
    }
}

fn deck_argument(argv: &[String], cwd: &str) -> Option<PathBuf> {
    let mut arguments = argv.iter().skip(1);
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            // A second instance cannot take over an HTTP share; ignore it.
            "--share" => return None,
            "--port" | "--lang" => {
                arguments.next();
            }
            other if other.starts_with('-') => {}
            other => {
                let path = PathBuf::from(other);
                let path = if path.is_absolute() {
                    path
                } else {
                    Path::new(cwd).join(path)
                };
                if is_deck_file(&path) {
                    return Some(path);
                }
            }
        }
    }
    None
}

fn reveal_library(app: &AppHandle) {
    // A portable exe has no library: when its last deck window is gone,
    // or its deck could not be opened at all, the process ends with it.
    let state = app.state::<AppState>();
    if state.session == Session::Portable {
        // The directory is removed on `RunEvent::Exit`, after the webviews
        // that hold files in it are gone.
        app.exit(0);
        return;
    }
    if let Some(window) = app.get_webview_window("main") {
        if !window.is_visible().unwrap_or(true) {
            let _ = window.show();
            let _ = window.set_focus();
        }
    }
}

/// Let the closing window finish tearing down before revealing the library.
fn reveal_library_after_close(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        reveal_library(&app);
    });
}

fn report(app: &AppHandle, message: impl Into<String>) {
    let message = message.into();
    eprintln!("{message}");
    app.dialog()
        .message(message)
        .title(t("preview.app_name"))
        .show(|_| {});
}

/// `canonicalize` produces `\\?\C:\...` on Windows; store the friendly form.
fn display_path(path: &Path) -> String {
    let text = path.to_string_lossy().to_string();
    #[cfg(windows)]
    {
        if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
            return format!(r"\\{rest}");
        }
        if let Some(rest) = text.strip_prefix(r"\\?\") {
            return rest.to_string();
        }
    }
    text
}

fn is_deck_file(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case(EXTENSION))
}

fn ensure_extension(mut path: PathBuf, extension: &str) -> PathBuf {
    if path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_none_or(|value| !value.eq_ignore_ascii_case(extension))
    {
        path.set_extension(extension);
    }
    path
}

async fn pick_deck_file(app: &AppHandle) -> Option<PathBuf> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_title(t("preview.dialog.open_title"))
        .add_filter(t("preview.dialog.filter"), &[EXTENSION])
        .pick_file(move |path| {
            let _ = tx.send(path);
        });
    rx.await
        .ok()
        .flatten()
        .and_then(|path| path.into_path().ok())
}

async fn pick_folder(app: &AppHandle, title: &str) -> Option<PathBuf> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_title(title)
        .pick_folder(move |path| {
            let _ = tx.send(path);
        });
    rx.await
        .ok()
        .flatten()
        .and_then(|path| path.into_path().ok())
}

async fn pick_save_path(
    app: &AppHandle,
    title: &str,
    suggested: &Path,
    filter: &str,
    extension: &str,
) -> Option<PathBuf> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let mut dialog = app
        .dialog()
        .file()
        .set_title(title)
        .add_filter(filter, &[extension]);
    if let Some(parent) = suggested.parent() {
        dialog = dialog.set_directory(parent);
    }
    if let Some(name) = suggested.file_name() {
        dialog = dialog.set_file_name(name.to_string_lossy().to_string());
    }
    dialog.save_file(move |path| {
        let _ = tx.send(path);
    });
    rx.await
        .ok()
        .flatten()
        .and_then(|path| path.into_path().ok())
}

enum Launch {
    Gui {
        deck: Option<PathBuf>,
    },
    Share {
        archive: PathBuf,
        port: u16,
        language: Option<String>,
    },
}

fn parse_launch() -> Launch {
    let mut deck = None;
    let mut archive = None;
    let mut port = 0u16;
    let mut language = None;
    let mut arguments = std::env::args().skip(1);

    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--share" => {
                let Some(path) = arguments.next() else {
                    usage_error(t("preview.cli.share_requires_path"));
                };
                archive = Some(PathBuf::from(path));
            }
            "--port" => {
                let Some(value) = arguments.next() else {
                    usage_error(t("preview.cli.port_requires_value"));
                };
                port = value
                    .parse()
                    .unwrap_or_else(|_| usage_error(t("preview.cli.port_invalid")));
            }
            "--lang" => {
                let Some(value) = arguments.next() else {
                    usage_error(t("preview.cli.lang_requires_value"));
                };
                if !document::valid_lang(&value) {
                    usage_error(&f("preview.cli.lang_invalid", &[("value", &value)]));
                }
                language = Some(value);
            }
            "-h" | "--help" => {
                print_help();
                std::process::exit(0);
            }
            other if other.starts_with('-') => {
                usage_error(&f("preview.cli.unknown_arg", &[("arg", other)]));
            }
            other => deck = Some(PathBuf::from(other)),
        }
    }

    match archive {
        Some(archive) => Launch::Share {
            archive,
            port,
            language,
        },
        None => {
            if port != 0 {
                usage_error(t("preview.cli.port_needs_share"));
            }
            if language.is_some() {
                usage_error(t("preview.cli.lang_needs_share"));
            }
            Launch::Gui { deck }
        }
    }
}

fn print_help() {
    println!(
        "{}",
        f(
            "preview.cli.help",
            &[("version", env!("CARGO_PKG_VERSION"))],
        )
    );
}

fn usage_error(message: &str) -> ! {
    eprintln!("{message}\n");
    print_help();
    std::process::exit(2);
}

fn run_share(archive: PathBuf, port: u16, language: Option<String>) {
    if !archive.is_file() {
        eprintln!(
            "{}",
            f(
                "preview.error.file_missing",
                &[("path", &archive.display().to_string())],
            )
        );
        std::process::exit(1);
    }

    let cache = tempfile::tempdir().unwrap_or_else(|error| {
        eprintln!(
            "{}",
            f("preview.error.tempdir", &[("error", &error.to_string())])
        );
        std::process::exit(1);
    });
    let cached = slidev_pack_core::extract_cached(&archive, cache.path()).unwrap_or_else(|error| {
        eprintln!(
            "{}",
            f("preview.error.extract", &[("error", &error.to_string())])
        );
        std::process::exit(1);
    });

    let runtime = tokio::runtime::Runtime::new().unwrap_or_else(|error| {
        eprintln!(
            "{}",
            f("preview.error.runtime", &[("error", &error.to_string())])
        );
        std::process::exit(1);
    });
    let token = Uuid::new_v4().simple().to_string();
    let title = cached.title;
    let settings = Arc::new(SettingsStore::empty());
    if let Some(language) = language {
        settings
            .set_language_override(Some(language))
            .unwrap_or_else(|error| {
                eprintln!("{error}");
                std::process::exit(1);
            });
    }
    let running = runtime
        .block_on(server::start(
            server::wildcard(),
            port,
            cached.root,
            cached.base,
            cached.entry,
            token.clone(),
            settings,
        ))
        .unwrap_or_else(|error| {
            eprintln!(
                "{}",
                f(
                    "preview.error.share_start",
                    &[("error", &error.to_string())],
                )
            );
            std::process::exit(1);
        });

    let urls = server::share_urls(running.port, &token);
    println!("{}", f("preview.share.started", &[("title", &title)]));
    for url in &urls {
        println!("  {url}");
    }
    println!("{}", t("preview.share.footer"));

    let _ = runtime.block_on(tokio::signal::ctrl_c());
    drop(running);
}

fn main() {
    let deck = match parse_launch() {
        Launch::Share {
            archive,
            port,
            language,
        } => {
            run_share(archive, port, language);
            return;
        }
        Launch::Gui { deck } => deck,
    };
    // A bundled exe carries its deck after its own image. A deck named on
    // the command line wins over it, as in any other launch; the bundle is
    // then ignored and this is an ordinary launch.
    let portable = deck.is_none()
        && std::env::current_exe()
            .ok()
            .and_then(|exe| slidev_pack_core::embedded_deck(&exe).ok().flatten())
            .is_some();

    let manager = Arc::new(windows::Manager::new(Arc::new(
        protocol::Registry::default(),
    )));
    let protocol_registry = manager.registry();
    let setup_manager = manager.clone();
    let settings = Arc::new(SettingsStore::empty());
    let protocol_settings = settings.clone();
    let setup_settings = settings.clone();

    let builder = tauri::Builder::default();
    // A portable exe owns its own process: two different bundles must not
    // hand their deck to each other, and there is no library to fall back to.
    let builder = if portable {
        builder
    } else {
        builder.plugin(tauri_plugin_single_instance::init(
            |app: &AppHandle, argv: Vec<String>, cwd: String| {
                handle_second_instance(app, argv, cwd);
            },
        ))
    };
    builder
        .register_uri_scheme_protocol("slidev", move |context, request| {
            protocol::handle(
                &protocol_registry,
                &protocol_settings,
                context.webview_label(),
                request,
            )
        })
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            if portable {
                setup_portable(app, setup_manager, setup_settings)
            } else {
                setup_installed(app, setup_manager, setup_settings, deck)
            }
        })
        .invoke_handler(tauri::generate_handler![
            app_info,
            settings_state,
            association_state,
            set_language_override,
            set_file_association,
            list_recents,
            remove_recent,
            remove_missing_recents,
            detect_scaffold_managers,
            start_scaffold,
            pick_project_dir,
            list_shares,
            stop_share,
            share_deck,
            open_deck,
            open_presenter,
            open_presenter_for_window,
            open_deck_dialog,
            bundle_deck_flow,
            cancel_pack,
            detect_source,
            pack_source,
            pick_pack_output
        ])
        .on_window_event(|window, event| match event {
            WindowEvent::CloseRequested { .. } => {
                if window.label() == "main" {
                    window.app_handle().exit(0);
                }
            }
            WindowEvent::Destroyed => {
                let app = window.app_handle();
                if let Some(state) = app.try_state::<AppState>() {
                    state.windows.detach(window.label());
                    if window.label() == "main" || !state.windows.is_idle() {
                        // Nothing to decide: the library's own close, or a
                        // deck closed while others remain.
                    } else if state.session == Session::Portable {
                        // Synchronous: Tauri exits as soon as the last window
                        // is gone, so a deferred task would never run.
                        reveal_library(app);
                    } else if state.session == Session::Deck {
                        reveal_library_after_close(app);
                    }
                }
            }
            WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. })
                if window.label() == "main" =>
            {
                for path in paths {
                    if is_deck_file(path) {
                        spawn_open(window.app_handle().clone(), path.clone());
                    } else if path.is_dir() {
                        // The pack dialog owns directory drops: it detects
                        // dist vs project and asks before building.
                        use tauri::Emitter;
                        let _ = window
                            .app_handle()
                            .emit("pack-drop", path.display().to_string());
                    }
                }
            }
            _ => {}
        })
        .build(tauri::generate_context!())
        .unwrap_or_else(|error| panic!("{}: {error}", t("preview.error.startup")))
        .run(|app, event| {
            // Tauri's exit path does not drop managed state, and the
            // webviews that keep files open in the portable session
            // directory outlive `WindowEvent::Destroyed`; this is the
            // first point at which the directory can actually go.
            if let tauri::RunEvent::Exit = event {
                if let Some(state) = app.try_state::<AppState>() {
                    if let Some(scratch) = &state._scratch {
                        let _ = fs::remove_dir_all(scratch.path());
                    }
                }
            }
        });
}

/// The installed app: library window, recents and settings on disk, cache
/// pruned against the recents list.
fn setup_installed(
    app: &tauri::App,
    manager: Arc<windows::Manager>,
    settings: Arc<SettingsStore>,
    deck: Option<PathBuf>,
) -> Result<(), Box<dyn std::error::Error>> {
    let cache_root = app.path().app_cache_dir()?.join("decks");
    let recents_path = app.path().app_config_dir()?.join("recents.json");
    let settings_path = app.path().app_config_dir()?.join("settings.json");
    let _ = fs::create_dir_all(&cache_root);
    let recents = recents::RecentStore::load(recents_path);
    // Copies of embedded decks outlive their bundle only while a recents
    // entry still points at them.
    prune_embedded(&cache_root, &recents.paths());
    // Decks no longer in the recents list are re-extracted on demand, so
    // their cache goes; a deck opened from the command line is recorded
    // first and survives the next start.
    slidev_pack_core::prune(
        &cache_root,
        std::time::SystemTime::now(),
        Some(&recents.hashes()),
    );
    settings.load_from(settings_path);
    let launch_deck = deck.as_ref().is_some_and(|path| is_deck_file(path));
    // Created here rather than declared in tauri.conf.json so that a
    // portable exe never instantiates it: a declared window exists before
    // `setup` runs, and destroying it there still flashes it and creates
    // a WebView2 profile in the user's directory.
    create_library_window(app)?;
    let backdrop = app
        .get_webview_window("main")
        .is_some_and(|window| apply_backdrop(&window));
    app.manage(AppState::new(
        cache_root,
        None,
        recents,
        manager,
        settings,
        backdrop,
        if launch_deck {
            Session::Deck
        } else {
            Session::Library
        },
    ));

    // The window starts hidden so its first painted frame is the real
    // UI. Show it anyway if the page never reports ready.
    if !launch_deck {
        let fallback = app.handle().clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs(5));
            if let Some(window) = fallback.get_webview_window("main") {
                if !window.is_visible().unwrap_or(true) {
                    let _ = window.show();
                }
            }
        });
    }

    if let Some(path) = deck {
        if is_deck_file(&path) {
            spawn_open(app.handle().clone(), path);
        }
    }
    Ok(())
}

/// The library window, hidden until its page has painted.
fn create_library_window(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let builder = WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title(t("preview.app_name"))
        .inner_size(980.0, 700.0)
        .min_inner_size(720.0, 520.0)
        .center()
        .visible(false);
    // Windows: custom title bar over a transparent window, so the page can
    // draw its own chrome and show the compositor backdrop underneath.
    #[cfg(windows)]
    let builder = builder
        .decorations(false)
        .transparent(true)
        .shadow(true)
        .no_redirection_bitmap(true);
    builder.build()?;
    Ok(())
}

/// Prefix of the portable session directory under the system temp dir.
const SESSION_PREFIX: &str = "slidev-preview-";

/// A bundled exe: only the embedded deck, in a temp directory under the
/// system temp dir. Nothing is written to the user's profile.
fn setup_portable(
    app: &tauri::App,
    manager: Arc<windows::Manager>,
    settings: Arc<SettingsStore>,
) -> Result<(), Box<dyn std::error::Error>> {
    sweep_stale_sessions(std::env::temp_dir().as_path());
    let session = tempfile::Builder::new().prefix(SESSION_PREFIX).tempdir()?;
    let cache_root = session.path().join("decks");
    let exe = std::env::current_exe()?;
    let deck = embedded_deck(&exe, &cache_root)
        .ok_or_else(|| io::Error::other("cannot materialize the embedded deck"))?;
    app.manage(AppState::new(
        cache_root,
        Some(Arc::new(session)),
        // No path: recents stay in memory and are never written.
        recents::RecentStore::load(PathBuf::new()),
        manager,
        settings,
        false,
        Session::Portable,
    ));
    spawn_open(app.handle().clone(), deck);
    Ok(())
}

/// Delete portable session directories left behind by earlier runs.
///
/// The exit path cannot remove its own directory: WebView2's browser
/// process outlives the app and keeps files open in it, and a crash skips
/// cleanup altogether. By the next portable launch those processes are
/// gone, so their directories go here. A directory modified within the
/// last minute is left alone: another bundle may be running beside this
/// one, since portable exes do not coordinate through a single instance.
fn sweep_stale_sessions(temp: &Path) {
    let minute = std::time::Duration::from_secs(60);
    let now = std::time::SystemTime::now();
    let Ok(entries) = fs::read_dir(temp) else {
        return;
    };
    for entry in entries.flatten() {
        let is_session = entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.starts_with(SESSION_PREFIX));
        let idle = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|modified| now.duration_since(modified).ok())
            .is_some_and(|age| age > minute);
        if is_session && idle {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// The deck appended to this executable by `slidev-pack bundle`, copied
/// into `<cache_root>/embedded/<exe name>.slidevdeck` so the rest of the
/// app treats it like any other deck file.
///
/// The copy is written under a per-process temporary name and renamed into
/// place: a second launch of the same bundle never reads a half-written
/// archive, and an existing complete copy is reused as-is.
fn embedded_deck(exe: &Path, cache_root: &Path) -> Option<PathBuf> {
    let deck = slidev_pack_core::embedded_deck(exe).ok()??;
    let stem = exe
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("deck");
    let dir = cache_root.join("embedded");
    let target = dir.join(format!("{stem}.{EXTENSION}"));
    if target.is_file() && fs::metadata(&target).is_ok_and(|meta| meta.len() == deck.len) {
        return Some(target);
    }

    fs::create_dir_all(&dir).ok()?;
    let tmp = dir.join(format!(".{stem}.tmp-{}", std::process::id()));
    let copied = (|| -> std::io::Result<()> {
        let mut source = fs::File::open(exe)?;
        source.seek(std::io::SeekFrom::Start(deck.offset))?;
        let mut source = source.take(deck.len);
        let mut output = fs::File::create(&tmp)?;
        let written = io::copy(&mut source, &mut output)?;
        output.sync_all()?;
        if written != deck.len {
            return Err(std::io::Error::other("embedded deck is truncated"));
        }
        // Windows does not replace a file under an open rename, so drop the
        // handle first.
        drop(output);
        fs::rename(&tmp, &target)
    })();
    if let Err(error) = copied {
        let _ = fs::remove_file(&tmp);
        eprintln!("slidev-preview: {error}");
        return None;
    }
    Some(target)
}

/// Delete embedded-deck copies under `cache_root/embedded/` that no recent
/// entry refers to any more. Read errors are ignored: a leftover copy costs
/// disk space, nothing else.
fn prune_embedded(cache_root: &Path, keep: &[String]) {
    let dir = cache_root.join("embedded");
    let Ok(entries) = fs::read_dir(&dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = display_path(&entry.path());
        if !keep.contains(&path) {
            let _ = fs::remove_file(entry.path());
        }
    }
}
