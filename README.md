# Slidev Packager

[English](README.md) | [简体中文](README.zh-CN.md)

Pack a Slidev build into a single `.slidevdeck` file and preview it in a desktop app.

`slidev-pack` is a CLI that turns a `dist` directory into one archive. `slidev-preview` is a small desktop app (Tauri 2, system WebView) that opens those archives, can pack a `dist` directory itself, and can share a deck over HTTP on the local network. Both are built on `slidev-pack-core`, so the file format and its validation live in one place.

```
slidev build  ->  dist/  ->  slidev-pack  ->  deck.slidevdeck  ->  slidev-preview
```

## Why

`slidev build` produces a regular SPA: `index.html` references `/assets/...` and routing uses history mode (`/2`, `/presenter/`). Opening it over `file://` does not work, so a deck normally needs a dev server or a static host to be viewed. A `.slidevdeck` file can be emailed, put on a USB stick, or attached to a release, and opened with a double click.

## Install

**Windows**: download the installer from the Releases page. It installs into `%LocalAppData%\Programs\Slidev Preview` for the current user, without admin rights. Optional tasks add the install directory to `PATH` and associate `.slidevdeck` files.

**Other platforms** (and Windows, if you prefer): build from source.

### Build from source

Requires Rust 1.90 or newer, and Node `^20.19` or `>=22.12` (what Vite 8 needs). The UI is bundled by [Vite](https://vite.dev/) at compile time: the `slidev-preview` build script runs `npm run build`, so there is no separate frontend step.

- **Windows**: WebView2 Runtime (included with Windows 11)
- **macOS**: system WebKit
- **Linux**: `webkit2gtk-4.1`, `libsoup-3.0` and the GTK 3 development packages

```bash
npm install          # once, and after package.json changes
cargo build --release
# target/release/slidev-pack
# target/release/slidev-preview
```

`npm install` must have run first. If npm cannot start or the bundle fails, the build script names the cause and the `npm install` fix.

### Windows installer

Requires the Node toolchain from [Build from source](#build-from-source) with `npm install` already run, and [Inno Setup](https://jrsoftware.org/isdl.php) 7.x. The script's `cargo build --release` bundles the UI through the build script.

```powershell
pwsh installer/build-installer.ps1            # cargo build --release, then ISCC
pwsh installer/build-installer.ps1 -SkipBuild # re-run ISCC only
```

The result is `target/installer/slidev-packager-<version>-x64-setup.exe`. The version is read from `Cargo.toml`; `-Version` overrides it. The installer is not code-signed.

## CLI

```bash
# Pack a build. Output defaults to <project>/<project>.slidevdeck.
slidev-pack pack ./my-deck/dist

# Choose the output path and a title
slidev-pack pack ./my-deck/dist -o ./q4-review.slidevdeck --title "Q4 Review"

# Overwrite an existing file
slidev-pack pack ./my-deck/dist --force

# Inspect an archive
slidev-pack info q4-review.slidevdeck
slidev-pack info q4-review.slidevdeck --json

# Extract (defaults to a directory next to the archive)
slidev-pack unpack q4-review.slidevdeck -o ./out

# Merge a deck and the previewer into one portable .exe
slidev-pack bundle q4-review.slidevdeck            # -> q4-review.exe
slidev-pack bundle q4-review.slidevdeck -o "Q4 Review.exe" --viewer path/to/slidev-preview.exe
```

`pack` requires an `index.html` in the source directory and refuses to write the archive into that same directory. `unpack` refuses a non-empty destination unless `--force` is given.

`bundle` copies `slidev-preview[.exe]` from next to `slidev-pack` (or `--viewer`) and appends the deck and a 32-byte trailer. The result is a normal executable: double-clicking it opens the deck with the previewer, no installation needed. It needs the WebView2 Runtime on the target machine (built into Windows 11). The output defaults to `<deck>.exe` next to the deck; `--force` overwrites an existing file.

## Desktop app

```bash
slidev-preview                          # open the library
slidev-preview ./q4-review.slidevdeck   # open a deck directly
```

- **Open** a `.slidevdeck` file, or drop one onto the window. Dropping a folder packs it (see **Pack Slidev project**). Recent decks are listed in the library.
- **New Slidev project** runs the official scaffold (`pnpm create slidev` or `npm init slidev@latest`) in a terminal window. The button appears when pnpm or npm is found on `PATH`; the scaffold's own prompts are answered in the terminal.
- **Pack Slidev project** takes a folder and detects what it is: a built `dist` (has `index.html`) is packed as is; a Slidev project (has `slides.md`) is built first with `<manager> run build`, with the build output shown in the dialog. The package manager is read from the lockfile (`pnpm-lock.yaml`, `yarn.lock`, `bun.lock`, `package-lock.json`), else the first of pnpm / yarn / bun / npm found on `PATH`. The output is a `.slidevdeck`, or a portable `.exe` that opens without the previewer. Folders can also be dropped onto the window; they open the same dialog with the folder filled in. Closing the dialog during a build cancels it.
- Each deck opens in its own window. Opening the same file again focuses the existing window.
- **Presenter window** (in the `...` menu of a recent deck, or in the menu injected at the bottom left of a deck) opens `/presenter/` for the same deck in a second window.
- **Share** serves a deck over HTTP so phones and other machines on the LAN can view it. See [Sharing](#sharing).
- Closing the library window quits the app and all deck windows.

The app is single-instance: launching it again (for example by double-clicking another `.slidevdeck`) hands the argument to the running instance.

When a deck is opened through a file association or from the command line, only the deck window is shown and the library stays hidden until the last deck window is closed.

On Windows the main window has a custom title bar. On Windows 11 it uses the Mica material; on Windows 10 it falls back to an opaque background. macOS and Linux keep the native title bar.

A bundled `.exe` (see [`slidev-pack bundle`](#cli)) runs in portable mode: it opens its embedded deck and nothing else. There is no library, recents, sharing or file association; the deck's **presenter window** and the **content language** setting still work, but the language choice is not remembered. The session (extracted deck and WebView2 profile) lives in a `slidev-preview-*` directory under the system temp folder, not in the user's profile. It is removed on exit where Windows allows it, and whatever a crash or WebView2 leaves behind is swept by the next portable launch. Closing the last deck window ends the process. Passing another `.slidevdeck` on the command line starts a normal launch with that deck instead.

## How it works

The previewer does not start a web server. It extracts the archive into a content-addressed cache (keyed by the file's SHA-256) and serves that directory to the WebView through a custom protocol:

- Linux and macOS: `slidev://localhost/`
- Windows: `https://slidev.localhost/`

The extracted directory is the site root, so absolute asset paths resolve as they would on a static host. Extension-less paths that do not match a file fall back to the entry document, which is what history routing needs. Responses carry proper MIME types and support `Range` requests, so video and audio can seek. A single response is capped at 8 MiB and the browser requests further ranges as needed.

If `index.html` was built with `--base /sub/`, the window opens `/sub/` and the same directory is served under that prefix.

Every deck window is mapped to its own site root by its webview label. Closing a window unmounts it.

### Language of a deck

Browsers pick CJK fallback fonts from the document's `lang`. Slidev's default is `lang="en"`, which makes Simplified Chinese render with Japanese glyphs on many Linux systems. Either declare the language in the deck's frontmatter:

```yaml
---
lang: zh-CN
---
```

or override it in the previewer's settings, which rewrites `<html lang>` when serving the deck and leaves the archive untouched.

## Settings

The gear button in the top right (`Ctrl/⌘ + ,`) opens the settings page.

- **File association** registers `.slidevdeck` for the current user. Linux: a desktop entry and shared-mime-info definition under `$XDG_DATA_HOME`, plus `xdg-mime default`. Windows: `HKCU\Software\Classes`. On macOS the association has to be declared in the app bundle's `Info.plist` and cannot be changed at runtime. The association points at the current executable, so it has to be redone after moving the app.
- **Content language** forces the deck's `<html lang>`: follow the deck, `zh-CN`, `zh-TW`, `ja` or `en`. Open windows reload when it changes.

Settings are stored in `settings.json` in the app's config directory.

## Sharing

Sharing is opt-in. The app listens on a random port on all IPv4 interfaces and shows the LAN addresses in a "Sharing" panel; **Stop sharing** closes the listener.

From the command line:

```bash
slidev-preview --share ./q4-review.slidevdeck [--port 8000] [--lang zh-CN]
```

The URLs are printed to the terminal; `Ctrl+C` stops the server.

A share link looks like `http://192.168.1.20:52341/?key=<32 random hex characters>`. The first request exchanges the key for a session cookie and redirects to the same URL without the key, so it does not leak through `Referer` headers or browser history. After that the cookie authorizes the absolute asset requests.

Sharing uses plain HTTP and the link itself is the only credential. Use it on trusted networks only.

## File format

A `.slidevdeck` file is a ZIP archive that can be opened with any unzip tool. The only addition is `slidev-pack.json` at the root:

```json
{
  "format": "slidev-deck",
  "version": 1,
  "entry": "index.html",
  "title": "Q4 Review",
  "packed_at": "2026-10-23T06:55:00.119964614Z",
  "packager": "slidev-pack 0.1.0"
}
```

| Field | Description |
| --- | --- |
| `format` | Always `slidev-deck` |
| `version` | Format version. Archives with a newer version are refused. |
| `entry` | Entry document, relative to the archive root. `..` is rejected. |
| `title` | Optional. Inferred from `index.html`'s `<title>` when absent. |
| `packed_at` | Pack time, RFC 3339 |
| `packager` | Producing tool and version |

A plain ZIP without a manifest can be previewed as well; its entry is treated as `index.html`.

### Bundled `.exe`

A bundle is the previewer binary followed by the deck and a 32-byte trailer, all little-endian `u64`:

```text
<slidev-preview.exe><deck.slidevdeck><magic "SLIDECK1"><version 1><viewer length><deck length>
```

The previewer reads its own trailer at startup; Windows loads the file as an ordinary PE image and ignores the appended bytes. This also means bundles cannot be Authenticode-signed: a signature covers the whole file.

## Localization

All user-facing text lives in JSON catalogs and the code only refers to keys:

- `crates/<crate>/locales/en.json`: the fallback. Every key must exist here.
- `crates/<crate>/locales/zh-CN.json`: Simplified Chinese.

Placeholders are written as `{path}` or `{error}`. The language is chosen once at startup from the system locale (`zh-CN` on Chinese systems, English elsewhere). Missing keys fall back to English, then to the key name.

To add a language, copy `en.json` to `<locale>.json`, translate it, and add one line to the catalog list in the crate's `i18n.rs`. Tests check that every key referenced from the Rust sources and the UI exists, and that each locale covers every English key with the same set of placeholders.

## Security

- Extraction validates entry names with `enclosed_name` and rejects symbolic links, so an archive cannot write outside the destination.
- Limits: 100,000 files and 4 GiB extracted per archive.
- Local preview does not open a TCP port. The custom protocol is only reachable from the app's own WebView.
- Sharing listens on `0.0.0.0`, protected by a random key and a session cookie. There is no TLS and no rate limiting.
- The cache is keyed by content hash, written to a temporary directory first and renamed into place, so the same file is not extracted twice. On startup the app keeps the cache only for decks in the recent list and deletes everything else (decks removed from the list, crash-left temporary directories, older format versions); a deleted deck is simply extracted again when reopened.

All decks in one app run share the same origin, so `localStorage` and similar site data are visible across them. Deck contents are treated as untrusted input and run in the WebView with the same level of trust as a web page opened in a browser.

## Known limitations

- No code signing. Windows SmartScreen may warn about the downloaded installer.
- Remote resources (fonts, video, embedded pages) still need network access.
- The presenter window has to be opened manually; there is no automatic placement on a second screen.
- Media is served in ranges. A request for a very large file without a `Range` header is still read into memory as a whole.

## Development

Run `npm install` once first: `cargo test` compiles the `slidev-preview` binary, whose build script bundles the UI with npm.

```bash
cargo test                 # unit and integration tests
cargo test -p slidev-pack-core
cargo fmt --check
cargo clippy --all-targets
```

`tests/gui/test_share.py` drives the share flow through the real WebView. It needs a debug build (`cargo build -p slidev-preview`), `tauri-driver` on `PATH`, and a matching `msedgedriver` (pass its path with `--native-driver` if it is not on `PATH`). It only runs on Windows and touches the real `recents.json`, which it backs up and restores.

## Repository layout

```
crates/slidev-pack-core    archive format, packing, extraction, message catalogs
crates/slidev-pack-cli     the slidev-pack binary
crates/slidev-preview      the desktop app
src/                      UI source, one ES module per component, bundled into dist/
installer/                Windows installer script
tests/gui/                WebDriver-based GUI test
```

## License

Apache-2.0. See [LICENSE](LICENSE).
