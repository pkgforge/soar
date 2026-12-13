//! Writes stav literals, for files that soar generates.

const KEYWORDS: [&str; 21] = [
    "let", "fn", "struct", "type", "match", "try", "if", "else", "for", "in", "import", "include",
    "as", "part", "self", "true", "false", "none", "absent", "where", "block",
];

/// Returns `text` as a stav string literal that means exactly `text`.
pub fn string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '#' => out.push_str("\\#"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Returns `text` as a block label or map key: bare when it is a plain
/// word, and a string literal otherwise.
pub fn label(text: &str) -> String {
    let mut chars = text.chars();
    let word = chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !KEYWORDS.contains(&text);
    if word { text.to_owned() } else { string(text) }
}

#[cfg(test)]
#[path = "stav_tests.rs"]
mod tests;
