use std::sync::LazyLock;

use slidev_pack_core::i18n::Catalogs;

/// The CLI's catalogs; adding a language is one more line here.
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

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(source: &str) -> Vec<&str> {
        let prefix = "\"cli.";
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
        let source = include_str!("main.rs");
        let keys = keys(source);
        assert!(!keys.is_empty());
        for key in keys {
            assert!(
                CATALOGS.catalog("en").unwrap().contains(key),
                "missing CLI locale key: {key}"
            );
        }
    }

    #[test]
    fn every_locale_covers_the_default() {
        CATALOGS.assert_parity();
    }
}
