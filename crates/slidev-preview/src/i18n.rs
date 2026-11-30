use std::collections::BTreeMap;
use std::sync::LazyLock;

use slidev_pack_core::i18n::Catalogs;

/// The preview's catalogs; adding a language is one more line here.
static CATALOGS: LazyLock<Catalogs> = LazyLock::new(|| {
    Catalogs::new(&[
        ("en", include_str!("../locales/en.json")),
        ("zh-cn", include_str!("../locales/zh-CN.json")),
    ])
});

pub fn t(key: &str) -> &str {
    CATALOGS.message(key)
}

pub fn f(key: &str, args: &[(&str, &str)]) -> String {
    CATALOGS.format(key, args)
}

/// Messages sent to the library window (`ui.*` only). The frontend renders
/// whatever language the backend selected.
pub fn ui_messages() -> BTreeMap<String, String> {
    CATALOGS
        .active()
        .messages()
        .iter()
        .filter(|(key, _)| key.starts_with("ui."))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys_in(source: &str, needle: &str) -> Vec<String> {
        let mut keys = Vec::new();
        let mut rest = source;
        while let Some(position) = rest.find(needle) {
            let after = &rest[position + needle.len()..];
            let Some(end) = after.find('"') else {
                break;
            };
            keys.push(after[..end].to_string());
            rest = &after[end..];
        }
        keys
    }

    #[test]
    fn ui_references_have_messages() {
        let html = include_str!("../../../index.html");
        let mut referenced = keys_in(html, "data-i18n=\"");
        referenced.extend(keys_in(html, "data-i18n-title=\""));
        referenced.extend(keys_in(html, "data-i18n-aria=\""));
        // Every frontend module, so splitting the script into components
        // cannot drop keys from this check. The list is explicit; the
        // guard below fails if a module is added without being listed.
        const MODULES: &[&str] = &[
            include_str!("../../../src/main.js"),
            include_str!("../../../src/data.js"),
            include_str!("../../../src/dom.js"),
            include_str!("../../../src/menu.js"),
            include_str!("../../../src/new-project.js"),
            include_str!("../../../src/pack.js"),
            include_str!("../../../src/recents.js"),
            include_str!("../../../src/settings.js"),
            include_str!("../../../src/shares.js"),
            include_str!("../../../src/tauri.js"),
            include_str!("../../../src/toast.js"),
            include_str!("../../../src/window.js"),
        ];
        let on_disk = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../src"))
            .expect("frontend src/ directory")
            .filter_map(|entry| {
                let path = entry.ok()?.path();
                let name = path.file_name()?.to_str()?.to_string();
                (name.ends_with(".js") && name != "deck.js").then_some(name)
            })
            .count();
        assert_eq!(
            on_disk,
            MODULES.len(),
            "a frontend module was added or removed without updating this list"
        );
        for script in MODULES {
            referenced.extend(keys_in(script, "t(\""));
        }
        assert!(!referenced.is_empty());
        for key in referenced {
            if !key.starts_with("ui.") && !key.starts_with("preview.") {
                // False positive such as `createElement("div")`.
                continue;
            }
            assert!(
                CATALOGS.catalog("en").unwrap().contains(&key),
                "missing locale key referenced by the UI: {key}"
            );
        }
    }

    #[test]
    fn preview_messages_exist() {
        let english = CATALOGS.catalog("en").unwrap();
        assert!(english.contains("preview.error.extract"));
        assert!(english.contains("preview.cli.help"));
        assert!(english.contains("ui.locale"));
    }

    fn source_keys<'a>(source: &'a str, prefix: &str) -> Vec<&'a str> {
        let mut found = Vec::new();
        let mut rest = source;
        while let Some(position) = rest.find(prefix) {
            let after = &rest[position + prefix.len()..];
            let Some(end) = after.find('"') else {
                break;
            };
            found.push(&rest[position + 1..position + prefix.len() + end]);
            rest = &after[end..];
        }
        found
    }

    #[test]
    fn source_keys_are_localized() {
        let english = CATALOGS.catalog("en").unwrap();
        for source in [
            include_str!("main.rs"),
            include_str!("server.rs"),
            include_str!("protocol.rs"),
            include_str!("document.rs"),
            include_str!("association.rs"),
            include_str!("settings.rs"),
        ] {
            for key in source_keys(source, "\"preview.") {
                assert!(english.contains(key), "missing preview locale key: {key}");
            }
        }
    }

    #[test]
    fn every_locale_covers_the_default() {
        CATALOGS.assert_parity();
    }

    /// Tauri refuses every command the window's capability does not list, so
    /// a handler missing from `permissions/library.toml` fails at runtime
    /// with "acl not allowed" and nothing else. Keep the two lists identical.
    #[test]
    fn every_command_is_allowed_for_the_library() {
        let source = include_str!("main.rs");
        let start = source
            .find("generate_handler![")
            .expect("generate_handler! block");
        let end = start + source[start..].find(']').expect("end of block");
        let commands: std::collections::BTreeSet<&str> = source
            [start + "generate_handler![".len()..end]
            .split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .collect();

        let toml = include_str!("../permissions/library.toml");
        let list_start = toml.find("commands.allow = [").expect("allow list");
        let list_end = list_start + toml[list_start..].find(']').expect("end of list");
        let allowed: std::collections::BTreeSet<&str> = toml[list_start..list_end]
            .lines()
            .filter_map(|line| line.trim().strip_prefix('"'))
            .filter_map(|rest| rest.split('"').next())
            .collect();

        assert_eq!(
            commands, allowed,
            "generate_handler! and permissions/library.toml differ"
        );
    }
}
