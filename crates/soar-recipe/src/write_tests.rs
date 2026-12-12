use super::*;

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
