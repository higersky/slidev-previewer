//! Best-effort inspection of the built `index.html`.
//!
//! Slidev/Vite emit absolute asset URLs (`/assets/...`), optionally prefixed by
//! the build base. The preview server needs to know that prefix so the SPA can
//! resolve its own resources.

/// Extract the text of the first `<title>` element.
pub fn detect_title(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let start = lower.find("<title")?;
    let open_end = lower[start..].find('>')? + start + 1;
    let end = lower[open_end..].find("</title>")? + open_end;
    let title = html[open_end..end].trim();
    if title.is_empty() {
        return None;
    }
    let title = title.strip_suffix(" - Slidev").unwrap_or(title);
    Some(decode_entities(title.trim()))
}

/// Determine the base path the SPA was built for. Always starts and ends with `/`.
pub fn detect_base(html: &str) -> String {
    if let Some(base) = find_base_href(html) {
        return normalize_base(&base);
    }
    if let Some(prefix) = find_asset_prefix(html) {
        return normalize_base(&prefix);
    }
    "/".to_string()
}

fn find_base_href(html: &str) -> Option<String> {
    let lower = html.to_ascii_lowercase();
    let mut offset = 0;
    while let Some(found) = lower[offset..].find("<base") {
        let start = offset + found;
        let end = lower[start..].find('>')? + start;
        let tag = &html[start..end];
        let tag_lower = tag.to_ascii_lowercase();
        if let Some(href) = tag_lower.find("href") {
            let after = tag[href + 4..].trim_start();
            if let Some(rest) = after.strip_prefix('=') {
                let rest = rest.trim_start();
                let quote = rest.chars().next()?;
                if quote == '"' || quote == '\'' {
                    let value = &rest[quote.len_utf8()..];
                    if let Some(close) = value.find(quote) {
                        return Some(value[..close].to_string());
                    }
                }
            }
        }
        offset = end;
    }
    None
}

fn find_asset_prefix(html: &str) -> Option<String> {
    let mut offset = 0;
    while let Some(found) = html[offset..].find("/assets/") {
        let at = offset + found;
        let before = &html[..at];
        let quote = before.rfind(['"', '\''])?;
        let prefix = &before[quote + 1..];
        if prefix.starts_with('/') {
            return Some(format!("{prefix}/"));
        }
        offset = at + 1;
    }
    None
}

fn normalize_base(raw: &str) -> String {
    let raw = raw.trim();
    if raw.is_empty()
        || raw == "."
        || raw == "./"
        || raw.starts_with("http://")
        || raw.starts_with("https://")
        || raw.starts_with("//")
    {
        return "/".to_string();
    }
    let mut base = if raw.starts_with('/') {
        raw.to_string()
    } else {
        format!("/{raw}")
    };
    if !base.ends_with('/') {
        base.push('/');
    }
    base
}

fn decode_entities(text: &str) -> String {
    text.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_is_detected_and_decoded() {
        let html = "<html><head><title> A &amp; B </title></head></html>";
        assert_eq!(detect_title(html).as_deref(), Some("A & B"));
    }

    #[test]
    fn slidev_suffix_is_removed_from_title() {
        let html = "<title>我的演示 - Slidev</title>";
        assert_eq!(detect_title(html).as_deref(), Some("我的演示"));
    }

    #[test]
    fn base_defaults_to_root() {
        assert_eq!(detect_base("<script src=\"/assets/app.js\"></script>"), "/");
        assert_eq!(detect_base("<p>nothing</p>"), "/");
    }

    #[test]
    fn base_is_detected_from_prefixed_assets() {
        let html = r#"<link rel="stylesheet" href="/deck/assets/app.css">"#;
        assert_eq!(detect_base(html), "/deck/");
    }

    #[test]
    fn base_tag_wins_over_assets() {
        let html = r#"<base href="/foo/"><script src="/foo/assets/app.js"></script>"#;
        assert_eq!(detect_base(html), "/foo/");
    }

    #[test]
    fn relative_base_falls_back_to_root() {
        assert_eq!(detect_base(r#"<base href="./">"#), "/");
        assert_eq!(
            detect_base(r#"<base href="https://cdn.example.com/">"#),
            "/"
        );
    }
}
