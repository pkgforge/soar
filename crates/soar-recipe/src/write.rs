//! Writes stav text: literals, labels, and the pin files that resolve
//! produces.

use crate::{Abi, Format};

const KEYWORDS: [&str; 21] = [
    "let", "fn", "struct", "type", "match", "try", "if", "else", "for", "in", "import", "include",
    "as", "part", "self", "true", "false", "none", "absent", "where", "block",
];

/// Returns `text` as a stav string literal that means exactly `text`.
pub(crate) fn string(text: &str) -> String {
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
pub(crate) fn label(text: &str) -> String {
    let mut chars = text.chars();
    let word = chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !KEYWORDS.contains(&text);
    if word { text.to_owned() } else { string(text) }
}

/// A downloaded file and its checksums.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fetched {
    /// Where it was downloaded from.
    pub url: String,
    /// Its BLAKE3 checksum, in hexadecimal.
    pub blake3: String,
    /// Its SHA-256 checksum, in hexadecimal.
    pub sha256: String,
    /// Its size in bytes.
    pub size: u64,
}

/// What a pin records for one artifact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinnedArtifact {
    /// The label of the artifact in the recipe.
    pub label: String,
    /// The downloaded file.
    pub file: Fetched,
    /// How it is packed.
    pub format: Format,
    /// What it needs from the host.
    pub abi: Abi,
    /// The side files of this artifact alone, by the path they install to.
    pub extras: Vec<(String, Fetched)>,
}

/// Returns the text of a pin file for a release published at `date`.
pub(crate) fn pin(
    date: &str,
    artifacts: &[PinnedArtifact],
    extras: &[(String, Fetched)],
) -> String {
    let mut out = format!("date = {}\n", string(date));
    for artifact in artifacts {
        out.push_str(&format!("\nartifact {} {{\n", label(&artifact.label)));
        out.push_str(&format!("  url = {}\n", string(&artifact.file.url)));
        out.push_str(&format!("  format = {}\n", format_name(artifact.format)));
        out.push_str(&format!("  abi = {}\n", abi(&artifact.abi)));
        out.push_str(&format!("  blake3 = {}\n", string(&artifact.file.blake3)));
        out.push_str(&format!("  sha256 = {}\n", string(&artifact.file.sha256)));
        out.push_str(&format!("  size = {}\n", artifact.file.size));
        for (to, fetched) in &artifact.extras {
            out.push_str(&extra(to, fetched, "  "));
        }
        out.push_str("}\n");
    }
    for (to, fetched) in extras {
        out.push('\n');
        out.push_str(&extra(to, fetched, ""));
    }
    stav::format(&out).unwrap_or(out)
}

fn extra(to: &str, fetched: &Fetched, indent: &str) -> String {
    format!(
        "{indent}extra {} {{\n{indent}  url = {}\n{indent}  blake3 = {}\n{indent}  sha256 = {}\n{indent}}}\n",
        label(to),
        string(&fetched.url),
        string(&fetched.blake3),
        string(&fetched.sha256),
    )
}

pub(crate) fn format_name(format: Format) -> &'static str {
    match format {
        Format::Binary => "binary",
        Format::Appimage => "appimage",
        Format::Onelf => "onelf",
    }
}

pub(crate) fn abi(abi: &Abi) -> String {
    match abi {
        Abi::Static => "static".to_owned(),
        Abi::Musl => "musl".to_owned(),
        Abi::Glibc {
            min,
        } => format!("glibc(min = {})", string(min)),
        Abi::Bundled => "bundled".to_owned(),
    }
}

#[cfg(test)]
#[path = "write_tests.rs"]
mod tests;
