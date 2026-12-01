//! Per-user file association for `.slidevdeck`.
//!
//! Linux uses the XDG desktop entry + shared-mime-info mechanism; Windows uses
//! `HKCU\Software\Classes`. macOS associations are declared in the app bundle
//! and cannot be changed at runtime.

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct Status {
    pub supported: bool,
    pub registered: bool,
    /// Localized explanation shown in the settings page.
    pub detail: String,
}

pub fn status() -> Status {
    platform::status()
}

pub fn set_enabled(enabled: bool) -> Result<Status, String> {
    platform::set_enabled(enabled)
}

#[cfg(target_os = "linux")]
mod platform {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use super::Status;
    use crate::i18n::{f, t};

    const MIME: &str = "application/x-slidevdeck";
    const DESKTOP_ID: &str = "slidev-preview.desktop";
    const ICON: &[u8] = include_bytes!("../icons/icon.png");

    #[derive(Debug, Clone)]
    struct Paths {
        data: PathBuf,
        config: PathBuf,
        exe: PathBuf,
    }

    fn paths() -> Option<Paths> {
        Some(Paths {
            data: data_home()?,
            config: config_home()?,
            exe: std::env::current_exe().ok()?,
        })
    }

    fn data_home() -> Option<PathBuf> {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share"))
            })
    }

    fn config_home() -> Option<PathBuf> {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
    }

    fn desktop_path(paths: &Paths) -> PathBuf {
        paths.data.join("applications").join(DESKTOP_ID)
    }

    fn mime_path(paths: &Paths) -> PathBuf {
        paths.data.join("mime/packages/slidevdeck.xml")
    }

    fn icon_path(paths: &Paths) -> PathBuf {
        paths
            .data
            .join("icons/hicolor/512x512/apps/slidev-preview.png")
    }

    pub fn status() -> Status {
        match paths() {
            Some(paths) => status_for(&paths),
            None => unsupported(),
        }
    }

    pub fn set_enabled(enabled: bool) -> Result<Status, String> {
        let paths = paths().ok_or_else(|| t("preview.assoc.detail_unsupported").to_string())?;
        if enabled {
            install(&paths)?;
        } else {
            uninstall(&paths)?;
        }
        Ok(status_for(&paths))
    }

    fn unsupported() -> Status {
        Status {
            supported: false,
            registered: false,
            detail: t("preview.assoc.detail_unsupported").to_string(),
        }
    }

    fn status_for(paths: &Paths) -> Status {
        let missing: Vec<&str> = ["xdg-mime", "update-mime-database"]
            .into_iter()
            .filter(|tool| !tool_exists(tool))
            .collect();
        if !missing.is_empty() {
            return Status {
                supported: false,
                registered: false,
                detail: f(
                    "preview.assoc.missing_tool",
                    &[("tool", &missing.join(" / "))],
                ),
            };
        }
        let registered = desktop_path(paths).is_file()
            && mime_path(paths).is_file()
            && query_default(paths).as_deref() == Some(DESKTOP_ID);
        Status {
            supported: true,
            registered,
            detail: f(
                "preview.assoc.detail_user",
                &[("exe", &paths.exe.display().to_string())],
            ),
        }
    }

    fn install(paths: &Paths) -> Result<(), String> {
        for tool in ["xdg-mime", "update-mime-database"] {
            if !tool_exists(tool) {
                return Err(f("preview.assoc.missing_tool", &[("tool", tool)]));
            }
        }

        let applications = paths.data.join("applications");
        let packages = paths.data.join("mime/packages");
        fs::create_dir_all(&applications).map_err(assoc_error)?;
        fs::create_dir_all(&packages).map_err(assoc_error)?;

        fs::write(mime_path(paths), mime_xml()).map_err(assoc_error)?;
        fs::write(desktop_path(paths), desktop_entry(paths)).map_err(assoc_error)?;
        if let Some(parent) = icon_path(paths).parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(icon_path(paths), ICON);

        run_update_mime(paths)?;
        let _ = Command::new("update-desktop-database")
            .arg(&applications)
            .output();
        run_with_env(paths, "xdg-mime", &["default", DESKTOP_ID, MIME], true)?;
        Ok(())
    }

    fn uninstall(paths: &Paths) -> Result<(), String> {
        let _ = fs::remove_file(desktop_path(paths));
        let _ = fs::remove_file(mime_path(paths));
        let _ = fs::remove_file(icon_path(paths));
        let _ = run_update_mime(paths);
        remove_association_entries(&paths.config.join("mimeapps.list"));
        remove_association_entries(&paths.data.join("applications/mimeapps.list"));
        Ok(())
    }

    fn run_update_mime(paths: &Paths) -> Result<(), String> {
        if !tool_exists("update-mime-database") {
            return Ok(());
        }
        run_with_env(
            paths,
            "update-mime-database",
            &[paths.data.join("mime").to_string_lossy().as_ref()],
            true,
        )
    }

    fn run_with_env(
        paths: &Paths,
        program: &str,
        args: &[&str],
        required: bool,
    ) -> Result<(), String> {
        let output = Command::new(program)
            .args(args)
            .env("XDG_DATA_HOME", &paths.data)
            .env("XDG_CONFIG_HOME", &paths.config)
            .output();
        match output {
            Ok(output) if output.status.success() => Ok(()),
            Ok(output) => {
                if required {
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    let message = stderr.trim();
                    Err(f(
                        "preview.assoc.failed",
                        &[(
                            "error",
                            if message.is_empty() {
                                "command failed"
                            } else {
                                message
                            },
                        )],
                    ))
                } else {
                    Ok(())
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound && !required => Ok(()),
            Err(error) => Err(f("preview.assoc.failed", &[("error", &error.to_string())])),
        }
    }

    fn tool_exists(tool: &str) -> bool {
        match Command::new(tool).arg("--help").output() {
            Ok(_) => true,
            Err(error) => error.kind() != std::io::ErrorKind::NotFound,
        }
    }

    fn query_default(paths: &Paths) -> Option<String> {
        let output = Command::new("xdg-mime")
            .args(["query", "default", MIME])
            .env("XDG_DATA_HOME", &paths.data)
            .env("XDG_CONFIG_HOME", &paths.config)
            .output()
            .ok()?;
        if !output.status.success() {
            return None;
        }
        let value = String::from_utf8_lossy(&output.stdout).trim().to_string();
        (!value.is_empty()).then_some(value)
    }

    fn desktop_entry(paths: &Paths) -> String {
        format!(
            "[Desktop Entry]\nType=Application\nName=Slidev Previewer\nComment={}\nExec={} %f\nIcon=slidev-preview\nTerminal=false\nCategories=Office;Viewer;\nMimeType={};\n",
            t("preview.assoc.mime_comment"),
            desktop_quote(&paths.exe),
            MIME
        )
    }

    fn desktop_quote(path: &Path) -> String {
        let mut quoted = String::from("\"");
        for character in path.to_string_lossy().chars() {
            if matches!(character, '"' | '`' | '$' | '\\') {
                quoted.push('\\');
            }
            if character == '%' {
                quoted.push_str("%%");
            } else {
                quoted.push(character);
            }
        }
        quoted.push('"');
        quoted
    }

    fn mime_xml() -> String {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <mime-info xmlns=\"http://www.freedesktop.org/standards/shared-mime-info\">\n\
             \x20 <mime-type type=\"{MIME}\">\n\
             \x20   <comment>{}</comment>\n\
             \x20   <glob pattern=\"*.slidevdeck\"/>\n\
             \x20 </mime-type>\n\
             </mime-info>\n",
            xml_escape(t("preview.assoc.mime_comment"))
        )
    }

    fn xml_escape(value: &str) -> String {
        value
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    }

    fn assoc_error(error: std::io::Error) -> String {
        f("preview.assoc.failed", &[("error", &error.to_string())])
    }

    fn remove_association_entries(path: &Path) {
        let Ok(text) = fs::read_to_string(path) else {
            return;
        };
        let mut changed = false;
        let mut lines = Vec::new();
        for line in text.lines() {
            if let Some((key, value)) = line.split_once('=') {
                if key.trim() == MIME {
                    let kept: Vec<&str> = value
                        .split(';')
                        .filter(|entry| {
                            let entry = entry.trim();
                            !entry.is_empty() && entry != DESKTOP_ID
                        })
                        .collect();
                    if kept.is_empty() {
                        changed = true;
                        continue;
                    }
                    let rebuilt = format!("{}={};", key.trim(), kept.join(";"));
                    if rebuilt != line {
                        changed = true;
                    }
                    lines.push(rebuilt);
                    continue;
                }
            }
            lines.push(line.to_string());
        }
        if changed {
            let _ = fs::write(path, format!("{}\n", lines.join("\n")));
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn test_paths(temp: &tempfile::TempDir) -> Paths {
            Paths {
                data: temp.path().join("data"),
                config: temp.path().join("config"),
                exe: temp.path().join("bin dir/slidev-preview"),
            }
        }

        #[test]
        fn installs_and_removes_linux_association() {
            let temp = tempfile::tempdir().unwrap();
            let paths = test_paths(&temp);

            install(&paths).unwrap();
            assert!(desktop_path(&paths).is_file());
            assert!(mime_path(&paths).is_file());
            let desktop = fs::read_to_string(desktop_path(&paths)).unwrap();
            assert!(desktop.contains("Exec=\""));
            assert!(desktop.contains("bin dir/slidev-preview\" %f"));

            let status = status_for(&paths);
            assert!(status.supported);
            assert!(status.registered);

            uninstall(&paths).unwrap();
            assert!(!desktop_path(&paths).is_file());
            assert!(!status_for(&paths).registered);
        }
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    use super::Status;
    use crate::i18n::{f, t};

    const PROG_ID: &str = "SlidevDeck.Document";
    const EXT_KEY: &str = r"HKCU\Software\Classes\.slidevdeck";
    /// Keep `reg.exe` from creating a console window inside the GUI process.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    fn prog_key() -> String {
        format!(r"HKCU\Software\Classes\{PROG_ID}")
    }

    pub fn status() -> Status {
        let exe = std::env::current_exe().unwrap_or_default();
        let command = format!(r"{}\shell\open\command", prog_key());
        let registered = query_value(EXT_KEY).as_deref() == Some(PROG_ID)
            && query_value(&command).is_some_and(|value| {
                value
                    .to_lowercase()
                    .contains(&exe.to_string_lossy().to_lowercase())
            });
        Status {
            supported: true,
            registered,
            detail: f(
                "preview.assoc.detail_user",
                &[("exe", &exe.display().to_string())],
            ),
        }
    }

    pub fn set_enabled(enabled: bool) -> Result<Status, String> {
        if enabled {
            install()?;
        } else {
            uninstall()?;
        }
        Ok(status())
    }

    fn install() -> Result<(), String> {
        let exe = std::env::current_exe().map_err(|error| assoc_error(&error.to_string()))?;
        let command = format!("\"{}\" \"%1\"", exe.display());
        let icon = format!("\"{}\",0", exe.display());

        reg(&["add", EXT_KEY, "/ve", "/t", "REG_SZ", "/d", PROG_ID, "/f"])?;
        reg(&[
            "add",
            &prog_key(),
            "/ve",
            "/t",
            "REG_SZ",
            "/d",
            t("preview.assoc.prog_name"),
            "/f",
        ])?;
        reg(&[
            "add",
            &format!(r"{}\shell\open\command", prog_key()),
            "/ve",
            "/t",
            "REG_SZ",
            "/d",
            &command,
            "/f",
        ])?;
        reg(&[
            "add",
            &format!(r"{}\DefaultIcon", prog_key()),
            "/ve",
            "/t",
            "REG_SZ",
            "/d",
            &icon,
            "/f",
        ])?;
        Ok(())
    }

    fn uninstall() -> Result<(), String> {
        if query_value(EXT_KEY).as_deref() == Some(PROG_ID) {
            let _ = reg(&["delete", EXT_KEY, "/f"]);
            let _ = reg(&["delete", &prog_key(), "/f"]);
        }
        Ok(())
    }

    fn reg(args: &[&str]) -> Result<(), String> {
        let output = reg_command()
            .args(args)
            .output()
            .map_err(|error| assoc_error(&error.to_string()))?;
        if output.status.success() {
            return Ok(());
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        Err(assoc_error(stderr.trim()))
    }

    fn query_value(key: &str) -> Option<String> {
        let output = reg_command().args(["query", key, "/ve"]).output().ok()?;
        if !output.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&output.stdout);
        for line in text.lines() {
            if let Some(index) = line.find("REG_SZ") {
                let value = line[index + "REG_SZ".len()..].trim();
                if !value.is_empty() {
                    return Some(value.to_string());
                }
            }
        }
        None
    }

    fn reg_command() -> Command {
        let mut command = Command::new("reg");
        command.creation_flags(CREATE_NO_WINDOW);
        command
    }

    fn assoc_error(message: &str) -> String {
        f("preview.assoc.failed", &[("error", message)])
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::Status;
    use crate::i18n::t;

    pub fn status() -> Status {
        Status {
            supported: false,
            registered: false,
            detail: t("preview.assoc.detail_macos").to_string(),
        }
    }

    pub fn set_enabled(_enabled: bool) -> Result<Status, String> {
        Err(t("preview.assoc.detail_macos").to_string())
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
mod platform {
    use super::Status;
    use crate::i18n::t;

    pub fn status() -> Status {
        Status {
            supported: false,
            registered: false,
            detail: t("preview.assoc.detail_unsupported").to_string(),
        }
    }

    pub fn set_enabled(_enabled: bool) -> Result<Status, String> {
        Err(t("preview.assoc.detail_unsupported").to_string())
    }
}
