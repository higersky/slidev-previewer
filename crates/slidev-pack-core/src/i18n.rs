//! Message catalogs loaded from JSON resources.
//!
//! One JSON file per locale per crate (`locales/en.json`,
//! `locales/zh-CN.json`). A crate embeds its files in a [`Catalogs`], which
//! owns everything locale-shaped: negotiation (exact tag, then language,
//! then the default), key lookup with English fallback, and iteration for
//! parity tests. The active locale is picked once at startup from the
//! system locale and never switched at runtime; missing keys fall back to
//! English, then to the key itself, so a partial translation can never
//! crash or leak a blank string.

use std::collections::BTreeMap;
use std::sync::LazyLock;

/// The fallback locale: every key must exist in this catalog.
pub const DEFAULT_LOCALE: &str = "en";

/// A flat key -> message catalog. Missing keys fall back to the key itself.
#[derive(Debug, Default)]
pub struct Catalog {
    messages: BTreeMap<String, String>,
}

impl Catalog {
    pub fn new(json: &str) -> Self {
        let messages = serde_json::from_str(json).unwrap_or_default();
        Self { messages }
    }

    pub fn message<'a>(&'a self, key: &'a str) -> &'a str {
        match self.messages.get(key) {
            Some(text) => text,
            None => key,
        }
    }

    pub fn contains(&self, key: &str) -> bool {
        self.messages.contains_key(key)
    }

    pub fn messages(&self) -> &BTreeMap<String, String> {
        &self.messages
    }

    pub fn format(&self, key: &str, args: &[(&str, &str)]) -> String {
        format_message(self.message(key), args)
    }
}

/// Replace `{name}` placeholders in a template.
pub fn format_message(template: &str, args: &[(&str, &str)]) -> String {
    let mut text = String::with_capacity(template.len());
    let mut rest = template;
    'outer: while let Some(open) = rest.find('{') {
        text.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            text.push_str(&rest[open..]);
            return text;
        };
        let name = &after[..close];
        for (key, value) in args {
            if name == *key {
                text.push_str(value);
                rest = &after[close + 1..];
                continue 'outer;
            }
        }
        text.push_str(&rest[open..open + close + 2]);
        rest = &after[close + 1..];
    }
    text.push_str(rest);
    text
}

/// The compiled-in catalogs of one crate, keyed by lowercase locale tag.
///
/// Every crate, including this one, goes through a `Catalogs` for its
/// messages. The entry named [`DEFAULT_LOCALE`] is the fallback.
pub struct Catalogs {
    locales: BTreeMap<&'static str, Catalog>,
}

impl Catalogs {
    /// Build from `(tag, json)` pairs. The `DEFAULT_LOCALE` entry must be
    /// present; that catalog is the fallback for every lookup.
    pub fn new(locales: &[(&'static str, &'static str)]) -> Self {
        let locales = locales
            .iter()
            .map(|(tag, json)| (*tag, Catalog::new(json)))
            .collect();
        Self { locales }
    }

    /// Resolve `key` in the active catalog, falling back to the default
    /// locale, then the raw key.
    pub fn message<'a>(&'a self, key: &'a str) -> &'a str {
        self.message_in(locale(), key)
    }

    /// Resolve `key` starting from a specific locale's catalog. Separate
    /// from [`Catalogs::message`] so tests do not depend on the system
    /// locale.
    pub fn message_in<'a>(&'a self, locale: &str, key: &'a str) -> &'a str {
        let active = self.catalog_for(locale);
        if active.contains(key) {
            active.message(key)
        } else {
            self.fallback().message(key)
        }
    }

    /// Look up a message and interpolate its placeholders.
    pub fn format(&self, key: &str, args: &[(&str, &str)]) -> String {
        format_message(self.message(key), args)
    }

    /// The catalog for `locale`, or the fallback when it has none.
    fn catalog_for(&self, locale: &str) -> &Catalog {
        self.locales.get(locale).unwrap_or_else(|| self.fallback())
    }

    /// The active (system-selected) catalog.
    pub fn active(&self) -> &Catalog {
        self.catalog_for(locale())
    }

    /// The fallback catalog: [`DEFAULT_LOCALE`] if present, else any.
    fn fallback(&self) -> &Catalog {
        self.locales.get(DEFAULT_LOCALE).unwrap_or_else(|| {
            self.locales
                .values()
                .next()
                .expect("Catalogs requires at least one locale")
        })
    }

    /// All embedded locale tags, for parity tests and enumeration.
    pub fn tags(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.locales.keys().copied()
    }

    /// A catalog by tag, for parity tests.
    pub fn catalog(&self, tag: &str) -> Option<&Catalog> {
        self.locales.get(tag)
    }

    /// Assert that every non-default locale covers the default's keys and
    /// keeps its `{name}` placeholder sets identical. Panics with the
    /// offending key otherwise; call from a unit test.
    pub fn assert_parity(&self) {
        let Some(default) = self.locales.get(DEFAULT_LOCALE) else {
            return;
        };
        for (tag, catalog) in &self.locales {
            if *tag == DEFAULT_LOCALE {
                continue;
            }
            let missing: Vec<_> = default
                .messages()
                .keys()
                .filter(|key| !catalog.contains(key))
                .collect();
            assert!(missing.is_empty(), "{tag} is missing keys: {missing:?}");
            for (key, template) in default.messages() {
                let Some(translated) = catalog.messages().get(key) else {
                    continue;
                };
                assert_eq!(
                    placeholders(template),
                    placeholders(translated),
                    "placeholder mismatch for {key} in {tag}"
                );
            }
        }
    }
}

/// The sorted `{name}` placeholders of a template.
fn placeholders(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            break;
        };
        found.push(after[..close].to_string());
        rest = &after[close + 1..];
    }
    found.sort();
    found
}

/// Standard locale negotiation: exact tag, then the language-only tag,
/// then nothing (caller falls back to the default).
///
/// An unmatched variant (e.g. zh-TW with only a zh-CN catalog) resolves to
/// None rather than a wrong-glyph sibling: better English text than
/// traditional readers getting simplified glyphs.
fn negotiate<'a>(tags: impl Iterator<Item = &'a str>, tag: &str) -> Option<String> {
    let tags: Vec<&str> = tags.collect();
    if tags.contains(&tag) {
        return Some(tag.to_string());
    }
    let language = tag.split(['-', '_']).next().unwrap_or_default();
    if tags.contains(&language) {
        return Some(language.to_string());
    }
    None
}

/// The locale this process selected at startup.
static ACTIVE: LazyLock<String> = LazyLock::new(system_locale);

/// The locale tag to use: an explicit override if valid, else negotiated
/// from the system locale.
fn system_locale() -> String {
    // Explicit override first: lets tests and users pin a locale without
    // changing the OS language.
    if let Ok(locale) = std::env::var("SLIDEV_PACK_LOCALE") {
        let lower = locale.to_ascii_lowercase();
        if let Some(resolved) = negotiate(CORE_CATALOGS.tags(), &lower) {
            return resolved;
        }
    }
    match sys_locale::get_locale() {
        Some(locale) => negotiate(CORE_CATALOGS.tags(), &locale.to_ascii_lowercase())
            .unwrap_or_else(|| DEFAULT_LOCALE.to_string()),
        None => DEFAULT_LOCALE.to_string(),
    }
}

/// The core crate's own catalogs.
static CORE_CATALOGS: LazyLock<Catalogs> = LazyLock::new(|| {
    Catalogs::new(&[
        ("en", include_str!("../locales/en.json")),
        ("zh-cn", include_str!("../locales/zh-CN.json")),
    ])
});

/// The active locale tag, lowercase ("en" or "zh-cn").
pub fn locale() -> &'static str {
    &ACTIVE
}

/// The crate's catalogs, for parity tests.
pub fn catalogs() -> &'static Catalogs {
    &CORE_CATALOGS
}

/// Look up a message; unknown keys fall back to English, then the key.
pub fn t(key: &str) -> &str {
    CORE_CATALOGS.message(key)
}

/// Look up a message and interpolate its placeholders.
pub fn format(key: &str, args: &[(&str, &str)]) -> String {
    CORE_CATALOGS.format(key, args)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interpolates_named_arguments() {
        let text = format_message(
            "{path} no index.html ({limit})",
            &[("path", "/tmp/dist"), ("limit", "10")],
        );
        assert_eq!(text, "/tmp/dist no index.html (10)");
    }

    #[test]
    fn keeps_unknown_placeholders() {
        assert_eq!(format_message("{missing}", &[]), "{missing}");
    }

    #[test]
    fn core_catalog_has_core_messages() {
        let english = CORE_CATALOGS.catalog("en").unwrap();
        assert!(english.contains("core.index_missing"));
        assert!(english.contains("core.error.io"));
        assert_ne!(english.message("core.untitled"), "core.untitled");
    }

    #[test]
    fn every_locale_covers_the_default() {
        CORE_CATALOGS.assert_parity();
    }

    #[test]
    fn lookup_falls_back_to_the_default_locale() {
        // Active hit, active miss with default hit, miss everywhere.
        let catalogs = Catalogs::new(&[
            ("en", r#"{"only-default": "default text"}"#),
            ("xx", r#"{"only-active": "active text"}"#),
        ]);
        assert_eq!(catalogs.message_in("xx", "only-active"), "active text");
        assert_eq!(catalogs.message_in("xx", "only-default"), "default text");
        assert_eq!(catalogs.message_in("xx", "nowhere"), "nowhere");
        assert_eq!(catalogs.message_in("en", "only-default"), "default text");
        // An unknown locale starts at the default catalog.
        assert_eq!(catalogs.message_in("zz", "only-default"), "default text");
    }

    #[test]
    fn negotiation_prefers_exact_then_language_then_none() {
        let tags = || ["en", "zh-cn"].into_iter();
        assert_eq!(negotiate(tags(), "zh-cn"), Some("zh-cn".to_string()));
        assert_eq!(negotiate(tags(), "en"), Some("en".to_string()));
        assert_eq!(negotiate(tags(), "en-us"), Some("en".to_string()));
        assert_eq!(negotiate(tags(), "en_US"), Some("en".to_string()));
        // An unmatched language resolves to nothing; zh-tw must not
        // silently become zh-cn.
        assert_eq!(negotiate(tags(), "zh-tw"), None);
        assert_eq!(negotiate(tags(), "ja"), None);
        assert_eq!(negotiate(tags(), ""), None);
    }

    #[test]
    fn real_catalogs_satisfy_the_fallback_invariant() {
        // The fallback is only sound if no default key resolves to itself.
        for key in CORE_CATALOGS.catalog("en").unwrap().messages().keys() {
            assert_ne!(
                CORE_CATALOGS.catalog("en").unwrap().message(key),
                key,
                "English catalog maps a key to itself: {key}"
            );
        }
    }

    fn keys(source: &str) -> Vec<&str> {
        let prefix = "\"core.";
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
        let sources = [
            include_str!("archive.rs"),
            include_str!("bundle.rs"),
            include_str!("cache.rs"),
            include_str!("error.rs"),
            include_str!("manifest.rs"),
        ];
        let english = CORE_CATALOGS.catalog("en").unwrap();
        for source in sources {
            for key in keys(source) {
                assert!(english.contains(key), "missing core locale key: {key}");
            }
        }
    }
}
