#!/usr/bin/env python3
"""End-to-end test of the share flow, driven through the real WebView.

Clicks through the library window the way a user would: open a recent
deck's "..." menu, click Share, wait for the share panel, click Stop, then
check that the shared endpoint served the deck and now refuses connections.
Menu items are found by position, not by label, so the test is locale
independent.

Windows only. Requires a debug build (cargo build -p slidev-preview),
tauri-driver on PATH and an msedgedriver matching the installed WebView2
runtime (pass its path with --native-driver if it is not on PATH):

    python tests/gui/test_share.py [--native-driver PATH/TO/msedgedriver.exe]

The app resolves its config directory through the Known Folder API, which
ignores APPDATA overrides, so the test cannot give it an isolated profile.
It backs up the real recents.json, seeds it with the scratch deck, and
restores it afterwards.
"""

import argparse
import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
APP = REPO / "target" / "debug" / "slidev-preview.exe"
POLL = 0.25
TIMEOUT = 15.0


class Wd:
    """Minimal WebDriver client (W3C subset) over tauri-driver."""

    def __init__(self, base):
        self.base = base
        self.session = None

    def _url(self, path):
        return f"{self.base}/session/{self.session}{path}"

    def post(self, path, body, root=False, timeout=30):
        url = self.base + path if root else self._url(path)
        data = json.dumps(body).encode()
        req = urllib.request.Request(
            url, data=data, headers={"Content-Type": "application/json"}
        )
        with urllib.request.urlopen(req, timeout=timeout) as response:
            return json.load(response)["value"]

    def new_session(self, app, args):
        caps = {
            "capabilities": {
                "alwaysMatch": {
                    "browserName": "wry",
                    "tauri:options": {
                        "application": str(app),
                        "args": args,
                        "webviewOptions": {},
                    },
                }
            }
        }
        # tauri-driver 2.0.0 emits webviewOptions unconditionally; the empty
        # dict keeps msedgedriver happy.
        value = self.post("/session", caps, root=True, timeout=60)
        self.session = value["sessionId"]
        return value

    def execute(self, script):
        return self.post(
            "/execute/sync", {"script": script, "args": []}, timeout=30
        )

    def window(self):
        """GET the current window handle; also nudges tauri-driver into
        attaching to the loaded page target rather than a blank one."""
        req = urllib.request.Request(self._url("/window"))
        with urllib.request.urlopen(req, timeout=30) as response:
            return json.load(response)["value"]

    def delete(self):
        if self.session:
            try:
                req = urllib.request.Request(
                    self._url(""), method="DELETE"
                )
                urllib.request.urlopen(req, timeout=10)
            except urllib.error.URLError:
                pass
            self.session = None


def wait_for(wd, script, timeout=TIMEOUT):
    """Poll an execute/sync script until it returns non-null.

    Transient HTTP errors (no such window while the WebView is still
    loading) are retried like a null result.
    """
    deadline = time.monotonic() + timeout
    last = None
    while time.monotonic() < deadline:
        try:
            last = wd.execute(script)
        except (urllib.error.URLError, urllib.error.HTTPError) as error:
            last = f"<error: {error}>"
        if last and not str(last).startswith("<error"):
            return last
        time.sleep(POLL)
    raise TimeoutError(f"condition never met: {script!r}, last={last!r}")


def http_status(url, headers=None, timeout=10):
    class NoRedirect(urllib.request.HTTPRedirectHandler):
        def redirect_request(self, req, fp, code, msg, headers, newurl):
            return None  # let the 3xx surface to the caller

    opener = urllib.request.build_opener(NoRedirect)
    req = urllib.request.Request(url, headers=headers or {})
    try:
        with opener.open(req, timeout=timeout) as response:
            return response.status
    except urllib.error.HTTPError as error:
        return error.code
    except urllib.error.URLError:
        return None  # refused / unreachable


def http_response(url, headers=None, timeout=10):
    """GET without following redirects; returns (status, headers)."""
    class NoRedirect(urllib.request.HTTPRedirectHandler):
        def redirect_request(self, req, fp, code, msg, headers, newurl):
            return None

    opener = urllib.request.build_opener(NoRedirect)
    req = urllib.request.Request(url, headers=headers or {})
    try:
        with opener.open(req, timeout=timeout) as response:
            return response.status, response.headers
    except urllib.error.HTTPError as error:
        return error.code, error.headers


def free_port():
    """Pick a port the kernel guarantees free for the next bind."""
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        return probe.getsockname()[1]


def build_deck(directory: Path):
    """Pack a minimal deck with the debug slidev-pack binary."""
    dist = directory / "dist"
    (dist / "assets").mkdir(parents=True)
    (dist / "index.html").write_text(
        "<!doctype html><html lang=\"en\"><head><title>GUITest Deck</title>"
        "</head><body>gui-test</body></html>",
        encoding="utf-8",
    )
    (dist / "assets" / "app.js").write_text("console.log('gui')",
                                            encoding="utf-8")
    archive = directory / "gui.slidevdeck"
    packer = REPO / "target" / "debug" / "slidev-pack.exe"
    subprocess.run(
        [str(packer), "pack", str(dist), "-o", str(archive), "--title",
         "GUITest"],
        check=True,
        capture_output=True,
    )
    assert archive.is_file(), "pack did not produce the archive"
    return archive


def backup_and_seed_recents(archive: Path):
    """Back up the real recents.json and prepend a working entry for the
    test deck. Returns the backup (None when no real file exists)."""
    appdata = Path(os.environ["APPDATA"])
    recents = appdata / "io.github.higersky.slidev-preview" / "recents.json"
    backup = None
    if recents.is_file():
        backup = recents.read_bytes()
        entries = json.loads(backup.decode("utf-8"))
    else:
        recents.parent.mkdir(parents=True, exist_ok=True)
        entries = []
    seed = {
        "path": str(archive),
        "title": "GUITest",
        "size": archive.stat().st_size,
        "opened_at": int(time.time()),
        # Required by RecentEntry: without it the whole list fails to
        # deserialize and the app starts empty. Names the cache directory,
        # so any fixed value works for a deck that is never opened.
        "hash": "gui-test-share",
    }
    entries = [seed] + [e for e in entries if e.get("path") != seed["path"]]
    recents.write_text(
        json.dumps(entries, ensure_ascii=False, indent=2), encoding="utf-8"
    )
    return backup


def restore_recents(backup):
    """Restore the real recents.json from the pre-test backup."""
    appdata = Path(os.environ["APPDATA"])
    recents = appdata / "io.github.higersky.slidev-preview" / "recents.json"
    if backup is None:
        recents.unlink(missing_ok=True)
    else:
        recents.write_bytes(backup)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--native-driver", default=None,
                        help="path to msedgedriver.exe")
    args = parser.parse_args()

    if not APP.is_file():
        sys.exit(f"app not built: {APP}; run cargo build -p slidev-preview")

    temp = Path(tempfile.mkdtemp(prefix="slidev-gui-test-"))

    tauri_driver = shutil.which("tauri-driver")
    if not tauri_driver:
        sys.exit("tauri-driver not found on PATH; cargo install tauri-driver")

    # Unique ports per run: a stale driver on a fixed port would silently
    # receive every request and the run would test someone else's session.
    port = free_port()
    native_port = free_port()
    driver_cmd = [tauri_driver]
    driver_cmd += ["--port", str(port), "--native-port", str(native_port)]
    if args.native_driver:
        driver_cmd += ["--native-driver", args.native_driver]
    driver = subprocess.Popen(
        driver_cmd,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
    )
    wd = Wd(f"http://127.0.0.1:{port}")

    failures = []

    def check(name, condition, detail=""):
        status = "ok  " if condition else "FAIL"
        print(f"{status} {name}" + (f" ({detail})" if not condition else ""))
        if not condition:
            failures.append(name)

    backup = None
    try:
        # The driver must be alive and own its port before we talk to it.
        deadline = time.monotonic() + TIMEOUT
        while True:
            if driver.poll() is not None:
                output = driver.stdout.read().decode(errors="replace")
                sys.exit(f"tauri-driver exited early:\n{output}")
            with socket.socket() as probe:
                if probe.connect_ex(("127.0.0.1", port)) == 0:
                    break
            if time.monotonic() > deadline:
                sys.exit("tauri-driver never started listening")
            time.sleep(POLL)

        # 1. Build the scratch deck. Launch WITHOUT args: passing a deck
        #    path starts the app in launch-deck mode where the library
        #    window stays hidden and msedgedriver's DevToolsActivePort
        #    handshake fails. Recents are seeded on disk instead.
        archive = build_deck(temp)
        backup = backup_and_seed_recents(archive)
        wd.new_session(APP, [])
        wd.window()

        # 2. The library window lists the seeded deck. Click refresh until
        # the row appears. No deck window is opened: the share flow does
        # not need one, and a second webview would steal the execute target.
        row = wait_for(wd, """
          const rows = [...document.querySelectorAll('.recents-item')];
          const row = rows.find(r =>
            r.querySelector('.deck-title')?.textContent.includes('GUITest'));
          if (!row) {
            document.getElementById('refresh').click();
            return null;
          }
          return row.querySelector('.deck-path').textContent;
        """, timeout=30)
        check("recents list shows the deck", bool(row), str(row))

        # 3. Open the row menu and click the share item (second item,
        #    presenter/share/remove order is fixed in app.js).
        wd.execute("""
          const rows = [...document.querySelectorAll('.recents-item')];
          const row = rows.find(r =>
            r.querySelector('.deck-title')?.textContent.includes('GUITest'));
          row.querySelector('.row-more').click(); return true;
        """)
        item = wait_for(wd, """
          const items = [...document.querySelectorAll('#menu button')];
          if (items.length < 2) return null;
          items[1].click(); return 'clicked';
        """)
        check("share menu item clicked", item == "clicked", str(item))

        # 4. The share panel renders loopback + LAN URLs with a key.
        url = wait_for(wd, """
          const url = [...document.querySelectorAll('.share-url')]
            .map(u => u.textContent)
            .find(u => u.includes('127.0.0.1') && u.includes('key='));
          return url || null;
        """)
        check("share panel shows a keyed loopback url", bool(url), str(url))
        base, key = url.split("?")[0], url.split("key=")[1]

        # 5. HTTP assertions against the real share server.
        check("no key is rejected (403)",
              http_status(base) == 403,
              str(http_status(base)))
        status, headers = http_response(url)
        set_cookie = headers.get("Set-Cookie", "") if headers else ""
        check(
            "key trades for a session cookie redirect",
            status == 302
            and f"slidev_share={key}" in set_cookie
            and headers.get("Location") == "/",
            f"status={status} set-cookie={set_cookie!r}",
        )
        cookie = {"Cookie": f"slidev_share={key}"}
        check("entry document serves with cookie (200)",
              http_status(base, cookie) == 200)
        check("assets serve with cookie (200)",
              http_status(base + "assets/app.js", cookie) == 200)
        check("missing assets 404 (not html)",
              http_status(base + "assets/nope.js", cookie) == 404)

        # 6. Click the stop button and wait for the panel to clear.
        wd.execute("""
          document.querySelector('.share-stop')?.click(); return true;
        """)
        gone = wait_for(wd, """
          return document.getElementById('shares-panel').hidden
            && document.querySelectorAll('.share-url').length === 0;
        """)
        check("share panel cleared after stop", bool(gone))

        # 7. The port must be released.
        deadline = time.monotonic() + TIMEOUT
        dead = False
        while time.monotonic() < deadline:
            with socket.socket() as probe:
                probe.settimeout(2)
                host, port = base.split("//")[1].split("/")
                host, port = host.split(":")
                dead = probe.connect_ex((host, int(port))) != 0
            if dead:
                break
            time.sleep(POLL)
        check("listener refuses after stop", dead)

    except Exception as error:  # noqa: BLE001 - report and fail
        failures.append(str(error))
        print(f"FAIL aborted: {error}")
    finally:
        restore_recents(backup)
        wd.delete()
        driver.terminate()
        try:
            driver.wait(timeout=5)
        except subprocess.TimeoutExpired:
            driver.kill()
        shutil.rmtree(temp, ignore_errors=True)

    if failures:
        print(f"gui test: {len(failures)} failure(s)")
        sys.exit(1)
    print("gui test: all checks passed")


if __name__ == "__main__":
    main()
