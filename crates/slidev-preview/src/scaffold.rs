//! Detecting JavaScript package managers and launching the official Slidev
//! scaffold in a visible terminal, per <https://sli.dev/guide/>.

use serde::Serialize;
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

#[derive(Serialize)]
pub struct ScaffoldManager {
    /// e.g. "pnpm" or "npm"
    pub name: String,
}

/// The official scaffold commands from the Slidev getting-started guide.
/// pnpm is the recommended package manager; npm is the fallback (Node >= 22.12).
/// Passing the project name lets the scaffold skip its first prompt.
fn scaffold_args(manager: &str, name: &str) -> Vec<String> {
    match manager {
        "pnpm" => vec!["create".into(), "slidev".into(), name.into()],
        "npm" => vec!["init".into(), "slidev@latest".into(), name.into()],
        other => {
            debug_assert!(false, "unsupported scaffold manager {other}");
            Vec::new()
        }
    }
}

/// A manager is usable when its `--version` runs at all. The scaffold itself
/// is interactive (`create-slidev` prompts for a template and a name), so we
/// only check availability here; the terminal owns the interaction.
pub(crate) fn usable(manager: &str) -> bool {
    #[cfg(windows)]
    let mut command = {
        // npm ships as npm.cmd; only the shell resolves PATHEXT, so probe
        // through cmd rather than CreateProcess. cmd still exits 0 when the
        // program is missing (9009 comes from the inner command), so the
        // exit code must be checked, not just the spawn.
        let mut command = Command::new("cmd");
        command.args(["/c", manager, "--version"]);
        command.creation_flags(CREATE_NO_WINDOW);
        command
    };
    #[cfg(not(windows))]
    let mut command = {
        let mut command = Command::new(manager);
        command.arg("--version");
        command
    };
    match command.output() {
        #[cfg(windows)]
        Ok(output) => output.status.success(),
        #[cfg(not(windows))]
        Ok(_) => true,
        // Anything other than "program not found" (e.g. permission denied)
        // still counts as present; the scaffold run will surface the real error.
        Err(error) => error.kind() != std::io::ErrorKind::NotFound,
    }
}

#[cfg(windows)]
pub(crate) const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Available package managers for the scaffold, pnpm first per the guide.
/// The wizard lets the user choose between the ones present.
pub fn detect() -> Vec<ScaffoldManager> {
    let mut managers = Vec::new();
    for name in ["pnpm", "npm"] {
        if usable(name) {
            managers.push(ScaffoldManager {
                name: name.to_string(),
            });
        }
    }
    managers
}

/// Open a terminal window in `workdir` running the official scaffold command
/// for `manager`. The terminal stays open (interactive prompts, install
/// progress); closing it does not affect the app.
pub fn launch(manager: &str, name: &str, workdir: &std::path::Path) -> Result<(), String> {
    let args = scaffold_args(manager, name);
    if args.is_empty() {
        return Err(format!("unknown package manager: {manager}"));
    }

    // The wizard already validated the directory; the terminal inherits it
    // directly so the scaffold creates the project where the user chose.
    let dir = workdir.to_path_buf();

    #[cfg(windows)]
    let result = {
        // `start` allocates the console through the shell, which survives a
        // GUI parent (a direct child console does not). The empty argument is
        // the window title: without it `start` would eat the first real
        // argument, and Rust quotes it as `""` on the wire. The new window
        // runs `cmd /k`, so failed runs keep their error message visible.
        let mut command = Command::new("cmd");
        command.args(["/c", "start", "", "/d"]).arg(".");
        command.arg("cmd").args(["/k", manager]).args(args);
        command.current_dir(&dir);
        command.creation_flags(CREATE_NO_WINDOW);
        command.spawn().map(|_| ())
    };

    #[cfg(not(windows))]
    let result = {
        let mut command = terminal_command(manager, args, &dir);
        command.current_dir(&dir);
        // spawn (not status): the terminal owns the interaction; waiting
        // here would block the command thread until it closes.
        command.spawn().map(|_| ())
    };

    result.map_err(|error| error.to_string())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn terminal_command(manager: &str, args: &[String], _dir: &std::path::Path) -> Command {
    let mut command = Command::new("x-terminal-emulator");
    command.arg("-e").arg(manager).args(args);
    command
}

#[cfg(target_os = "macos")]
fn terminal_command(manager: &str, args: &[String], dir: &std::path::Path) -> Command {
    // AppleScript runs in Terminal's own default cwd; embed the cd so the
    // project lands in the wizard's chosen directory.
    let quoted = format!("'{}'", dir.display().to_string().replace('\'', "'\\''"));
    let command_line = format!("cd {quoted} && {manager} {}", args.join(" "));
    let mut command = Command::new("osascript");
    command.arg("-e").arg(format!(
        "tell application \"Terminal\" to do script \"{}\"",
        command_line.replace('\"', "'\"'")
    ));
    command
}
