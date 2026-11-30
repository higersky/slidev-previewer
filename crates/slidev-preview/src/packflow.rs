//! Turning a directory on disk into a packaged deck: detect what kind of
//! directory it is, find the project's package manager and build output, and
//! run the build with its output streamed to the UI.
//!
//! Detection is by on-disk evidence only, so it works for a dropped folder
//! as well as for one chosen in a dialog:
//!
//! * **dist**: has `index.html` and no `slides.md`.
//! * **project**: has `slides.md` and `package.json`. The package manager is
//!   read from the lockfile (`pnpm-lock.yaml`, `yarn.lock`, `bun.lock`,
//!   `bun.lockb`, else `package-lock.json` → npm), falling back to whichever
//!   of pnpm / yarn / bun / npm is on PATH. The build output directory is
//!   taken from the `--out` / `-o` argument of `scripts.build`, else `dist`.
//! * anything else is not a Slidev directory.

use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::Path;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Source {
    Dist {
        /// The directory to pack.
        path: String,
    },
    Project {
        path: String,
        manager: String,
        /// Build output directory, absolute. May not exist until the build runs.
        dist: String,
        /// Whether the output directory exists already.
        built: bool,
    },
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct NotSlidev {
    pub path: String,
}

/// Classify `path`. `Err` carries the path back so the UI can show it.
pub fn detect(path: &Path) -> Result<Source, NotSlidev> {
    let shown = path.display().to_string();
    let has = |name: &str| path.join(name).is_file();
    if !path.is_dir() {
        return Err(NotSlidev { path: shown });
    }
    if has("slides.md") && has("package.json") {
        let manager = manager_for(path);
        let dist = path.join(build_out_dir(path).unwrap_or_else(|| "dist".into()));
        return Ok(Source::Project {
            path: shown,
            manager,
            built: dist.join("index.html").is_file(),
            dist: dist.display().to_string(),
        });
    }
    if has("index.html") && !has("slides.md") {
        return Ok(Source::Dist { path: shown });
    }
    Err(NotSlidev { path: shown })
}

/// The lockfile is authoritative: it is what `install` produced and what the
/// next `install` will honour. A project with `pnpm-lock.yaml` is a pnpm
/// project even when npm is also on PATH.
fn manager_for(project: &Path) -> String {
    const BY_LOCKFILE: [(&str, &str); 4] = [
        ("pnpm-lock.yaml", "pnpm"),
        ("yarn.lock", "yarn"),
        ("bun.lock", "bun"),
        ("bun.lockb", "bun"),
    ];
    for (file, manager) in BY_LOCKFILE {
        if project.join(file).is_file() {
            return manager.into();
        }
    }
    if project.join("package-lock.json").is_file() {
        return "npm".into();
    }
    // No lockfile: whichever the user has. Order follows the Slidev guide.
    ["pnpm", "yarn", "bun", "npm"]
        .into_iter()
        .find(|m| on_path(m))
        .map(str::to_string)
        .unwrap_or_else(|| "npm".into())
}

/// Reuse the scaffold probe: it already handles the Windows `.cmd` shim and
/// the `cmd` exit-code quirk.
fn on_path(manager: &str) -> bool {
    crate::scaffold::usable(manager)
}

/// `--out`/`-o` of `scripts.build`, when the script is `slidev build …`.
/// A `build` script that does something else (e.g. `vue-tsc && vite build`)
/// yields `None`, and the default `dist` is used.
fn build_out_dir(project: &Path) -> Option<String> {
    let package: serde_json::Value =
        serde_json::from_reader(fs::File::open(project.join("package.json")).ok()?).ok()?;
    let script = package.get("scripts")?.get("build")?.as_str()?;
    if !script.contains("slidev build") {
        return None;
    }
    let tokens: Vec<&str> = script.split_whitespace().collect();
    tokens.iter().enumerate().find_map(|(i, token)| {
        let value = match *token {
            "--out" | "-o" => tokens.get(i + 1)?,
            t => t.strip_prefix("--out=")?,
        };
        Some(value.trim_matches(['\'', '"']).to_string())
    })
}

#[derive(Clone, serde::Serialize)]
pub struct BuildLine {
    /// `stdout` or `stderr`.
    pub stream: String,
    pub line: String,
}

/// PID of the running build, so the dialog can cancel it. `None` when no
/// build is running. A build is a tree on Windows (`cmd` → `node`), so
/// cancelling kills the tree, not just the shell.
static RUNNING: std::sync::Mutex<Option<u32>> = std::sync::Mutex::new(None);

/// Kill the running build and its children. No-op when none is running.
pub fn cancel() {
    let Some(pid) = RUNNING.lock().ok().and_then(|pid| *pid) else {
        return;
    };
    #[cfg(windows)]
    {
        let mut command = std::process::Command::new("taskkill");
        command.args(["/F", "/T", "/PID", &pid.to_string()]);
        command.creation_flags(crate::scaffold::CREATE_NO_WINDOW);
        let _ = command.status();
    }
    #[cfg(not(windows))]
    {
        // POSIX: the shell only. Children it already spawned may outlive it.
        let _ = std::process::Command::new("kill")
            .arg("-TERM")
            .arg(pid.to_string())
            .status();
    }
}

/// Run `<manager> run build` in `project`, invoking `on_line` for every line
/// of output as it arrives. Returns an error when the build exits non-zero
/// (including when cancelled) or produces no `index.html` in `dist`.
pub fn build<F>(project: &Path, manager: &str, dist: &Path, on_line: F) -> Result<(), String>
where
    F: Fn(BuildLine) + Send + 'static,
{
    #[cfg(windows)]
    let mut command = {
        // npm & co. ship as `.cmd` shims; `cmd /c` resolves PATHEXT.
        let mut command = std::process::Command::new("cmd");
        command.args(["/c", manager, "run", "build"]);
        command.creation_flags(crate::scaffold::CREATE_NO_WINDOW);
        command
    };
    #[cfg(not(windows))]
    let mut command = {
        let mut command = std::process::Command::new(manager);
        command.args(["run", "build"]);
        command
    };
    let mut child = command
        .current_dir(project)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|error| format!("{manager}: {error}"))?;
    let pid = child.id();
    *RUNNING.lock().map_err(|_| "build lock poisoned")? = Some(pid);

    // Both pipes are drained concurrently (a full one would deadlock the
    // child); lines reach `on_line` through a single forwarder thread so
    // the callback runs on one thread only, while the child is still running.
    let (tx, rx) = std::sync::mpsc::channel::<BuildLine>();
    let forwarder = std::thread::spawn(move || {
        for line in rx {
            on_line(line);
        }
    });
    std::thread::scope(|scope| {
        let stdout = child.stdout.take().expect("piped");
        let tx_out = tx.clone();
        scope.spawn(move || pump("stdout", stdout, tx_out));
        let stderr = child.stderr.take().expect("piped");
        let tx_err = tx.clone();
        scope.spawn(move || pump("stderr", stderr, tx_err));
    });
    drop(tx);
    forwarder.join().ok();

    let status = child.wait().map_err(|error| error.to_string())?;
    if RUNNING.lock().is_ok_and(|running| *running == Some(pid)) {
        *RUNNING.lock().map_err(|_| "build lock poisoned")? = None;
    }
    if !status.success() {
        return Err(format!("{manager} run build exited with {status}"));
    }
    if !dist.join("index.html").is_file() {
        return Err(format!("no index.html in {}", dist.display()));
    }
    Ok(())
}

/// Forward every line of `reader` to `tx`, tagged with `stream`.
fn pump<R: std::io::Read>(stream: &'static str, reader: R, tx: std::sync::mpsc::Sender<BuildLine>) {
    for line in BufReader::new(reader).lines() {
        let line = line.unwrap_or_default();
        if tx
            .send(BuildLine {
                stream: stream.into(),
                line,
            })
            .is_err()
        {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dist_is_index_without_slides() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("index.html"), "<html></html>").unwrap();
        assert!(matches!(detect(temp.path()), Ok(Source::Dist { .. })));
    }

    #[test]
    fn project_needs_slides_and_package() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("slides.md"), "# s").unwrap();
        assert!(detect(temp.path()).is_err());
        fs::write(temp.path().join("package.json"), "{}").unwrap();
        assert!(matches!(detect(temp.path()), Ok(Source::Project { .. })));
    }

    #[test]
    fn empty_directory_is_not_slidev() {
        let temp = tempfile::tempdir().unwrap();
        assert!(detect(temp.path()).is_err());
    }

    #[test]
    fn lockfile_decides_the_manager() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("pnpm-lock.yaml"), "").unwrap();
        assert_eq!(manager_for(temp.path()), "pnpm");
        fs::remove_file(temp.path().join("pnpm-lock.yaml")).unwrap();
        fs::write(temp.path().join("yarn.lock"), "").unwrap();
        assert_eq!(manager_for(temp.path()), "yarn");
        fs::remove_file(temp.path().join("yarn.lock")).unwrap();
        fs::write(temp.path().join("package-lock.json"), "").unwrap();
        assert_eq!(manager_for(temp.path()), "npm");
    }

    #[test]
    fn out_dir_from_build_script() {
        let temp = tempfile::tempdir().unwrap();
        let cases = [
            ("slidev build --out build", Some("build")),
            ("slidev build -o out", Some("out")),
            ("slidev build --out=public", Some("public")),
            ("vue-tsc && vite build", None),
        ];
        for (script, expected) in cases {
            fs::write(
                temp.path().join("package.json"),
                format!(r#"{{"scripts":{{"build":"{script}"}}}}"#),
            )
            .unwrap();
            assert_eq!(build_out_dir(temp.path()).as_deref(), expected, "{script}");
        }
    }
}
