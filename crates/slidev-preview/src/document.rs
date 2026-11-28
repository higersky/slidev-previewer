//! Document-level rewrites applied while serving a deck.
//!
//! Browsers choose CJK fallback fonts from the document language. Slidev emits
//! `<html lang="en">` unless the deck declares `lang`, which makes Simplified
//! Chinese fall back to Japanese glyphs on Linux. The settings page can force a
//! language without touching the packed archive.

/// BCP 47 subset accepted by the settings page.
pub fn valid_lang(value: &str) -> bool {
    let bytes = value.as_bytes();
    (1..=35).contains(&bytes.len())
        && bytes[0].is_ascii_alphabetic()
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || *byte == b'-')
}

/// Replace (or add) the `lang` attribute on the first `<html>` tag.
pub fn inject_lang(html: &str, lang: &str) -> String {
    if !valid_lang(lang) {
        return html.to_string();
    }
    let lower = html.to_ascii_lowercase();
    let Some(start) = lower.find("<html") else {
        return html.to_string();
    };
    let tag_name_end = start + 5;
    let after_name = &lower[tag_name_end..];
    if !after_name
        .chars()
        .next()
        .is_some_and(|character| character.is_ascii_whitespace() || character == '>')
    {
        return html.to_string();
    }
    let Some(close) = after_name.find('>') else {
        return html.to_string();
    };
    let tag_end = tag_name_end + close;

    if let Some((value_start, value_end)) = find_attribute(&lower, tag_name_end, tag_end, "lang") {
        let mut output = String::with_capacity(html.len() + lang.len());
        output.push_str(&html[..value_start]);
        output.push_str(lang);
        output.push_str(&html[value_end..]);
        output
    } else {
        let mut output = String::with_capacity(html.len() + lang.len() + 8);
        output.push_str(&html[..tag_name_end]);
        output.push_str(" lang=\"");
        output.push_str(lang);
        output.push('"');
        output.push_str(&html[tag_name_end..]);
        output
    }
}

pub fn inject_lang_bytes(bytes: Vec<u8>, lang: &str) -> Vec<u8> {
    match String::from_utf8(bytes) {
        Ok(html) => inject_lang(&html, lang).into_bytes(),
        Err(error) => error.into_bytes(),
    }
}

/// Find an attribute in `<html ...>` and return the range of its value.
fn find_attribute(lower: &str, from: usize, to: usize, name: &str) -> Option<(usize, usize)> {
    let bytes = lower.as_bytes();
    let mut index = from;
    while index < to {
        if !bytes[index].is_ascii_whitespace() {
            index += 1;
            continue;
        }
        let mut cursor = index + 1;
        if !lower[cursor..to].starts_with(name) {
            index += 1;
            continue;
        }
        let name_end = cursor + name.len();
        // `data-lang` and `xml:lang` are not the document language.
        if name_end < to && !bytes[name_end].is_ascii_whitespace() && bytes[name_end] != b'=' {
            index += 1;
            continue;
        }
        cursor = name_end;
        while cursor < to && bytes[cursor].is_ascii_whitespace() {
            cursor += 1;
        }
        if cursor >= to || bytes[cursor] != b'=' {
            index += 1;
            continue;
        }
        cursor += 1;
        while cursor < to && bytes[cursor].is_ascii_whitespace() {
            cursor += 1;
        }
        if cursor >= to {
            return None;
        }
        let quote = bytes[cursor];
        if quote == b'"' || quote == b'\'' {
            let value_start = cursor + 1;
            let value_end = lower[value_start..to].find(quote as char)? + value_start;
            return Some((value_start, value_end));
        }
        let value_start = cursor;
        let mut value_end = value_start;
        while value_end < to && !bytes[value_end].is_ascii_whitespace() && bytes[value_end] != b'>'
        {
            value_end += 1;
        }
        if value_end > value_start {
            return Some((value_start, value_end));
        }
        return None;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_double_quoted_lang() {
        assert_eq!(
            inject_lang(r#"<html lang="en"><body></body></html>"#, "zh-CN"),
            r#"<html lang="zh-CN"><body></body></html>"#
        );
    }

    #[test]
    fn replaces_single_quoted_lang() {
        assert_eq!(
            inject_lang("<html class='deck' lang='en'>", "zh-CN"),
            "<html class='deck' lang='zh-CN'>"
        );
    }

    #[test]
    fn adds_lang_when_missing() {
        assert_eq!(
            inject_lang(r#"<html data-theme="dark">"#, "zh-CN"),
            r#"<html lang="zh-CN" data-theme="dark">"#
        );
    }

    #[test]
    fn ignores_unrelated_attributes() {
        let html = r#"<html data-lang="en" xml:lang="en">"#;
        assert_eq!(
            inject_lang(html, "zh-CN"),
            r#"<html lang="zh-CN" data-lang="en" xml:lang="en">"#
        );
        assert_eq!(
            inject_lang(r#"<html data-lang="en" lang="en">"#, "zh-CN"),
            r#"<html data-lang="en" lang="zh-CN">"#
        );
    }

    #[test]
    fn keeps_html_without_a_tag() {
        assert_eq!(inject_lang("plain text", "zh-CN"), "plain text");
    }

    #[test]
    fn rejects_invalid_language_values() {
        assert!(!valid_lang("zh CN"));
        assert!(!valid_lang(""));
        assert!(valid_lang("zh-CN"));
        assert!(valid_lang("sr-Latn-RS"));
    }
}
