use super::*;

#[test]
fn strings_mean_their_text() {
    assert_eq!(string("plain"), "\"plain\"");
    assert_eq!(string("a\"b\\c"), "\"a\\\"b\\\\c\"");
    assert_eq!(string("#{x}"), "\"\\#{x}\"");
}

#[test]
fn labels_are_bare_words_when_they_can_be() {
    assert_eq!(label("x86_64"), "x86_64");
    assert_eq!(label("LICENSE"), "LICENSE");
    assert_eq!(label("bin/pueued"), "\"bin/pueued\"");
    assert_eq!(label("7zip"), "\"7zip\"");
    assert_eq!(label("match"), "\"match\"");
}

#[test]
fn writes_a_formatted_pin() {
    let fetched = |url: &str| {
        Fetched {
            url: url.to_owned(),
            blake3: "b3".to_owned(),
            sha256: "s2".to_owned(),
            size: 7,
        }
    };
    let artifacts = [PinnedArtifact {
        label: "x86_64".to_owned(),
        file: fetched("https://example.com/a"),
        format: Format::Binary,
        abi: Abi::Glibc {
            min: "2.17".to_owned(),
        },
        extras: vec![("bin/d".to_owned(), fetched("https://example.com/d"))],
    }];
    let text = pin(
        "2026-01-01T00:00:00Z",
        &artifacts,
        &[("LICENSE".to_owned(), fetched("https://example.com/l"))],
    );
    assert!(text.starts_with("date = \"2026-01-01T00:00:00Z\"\n"));
    assert!(text.contains("  abi    = glibc(min = \"2.17\")\n"));
    assert!(text.contains("  extra \"bin/d\" {\n"));
    assert!(text.contains("\nextra LICENSE {\n"));
    assert_eq!(stav::format(&text).unwrap(), text);
}
