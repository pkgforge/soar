use super::{
    DESKTOP_ENTRY, PACKAGED_EXEC, SCHEME_MIME, UrlRequest, desktop_entry, parse, validate_spec,
};

fn exec_line(exe: &str) -> String {
    desktop_entry(exe)
        .lines()
        .find_map(|line| line.strip_prefix("Exec=").map(str::to_string))
        .expect("desktop entry has an Exec line")
}

#[test]
fn the_shipped_entry_still_says_what_registering_rewrites() {
    // Drift here would leave the registered entry pointing at whatever soar
    // is on PATH, or at nothing at all.
    assert!(DESKTOP_ENTRY.contains(PACKAGED_EXEC));
    assert!(DESKTOP_ENTRY.contains(&format!("MimeType={SCHEME_MIME};")));
    assert!(DESKTOP_ENTRY.contains("Terminal=false"));
}

#[test]
fn leaves_an_ordinary_path_unquoted() {
    // xdg-open's generic fallback resolves this with a plain `command -v`.
    assert_eq!(exec_line("/usr/bin/soar"), "/usr/bin/soar url %u");
}

#[test]
fn encodes_paths_the_exec_key_would_otherwise_misread() {
    // `%` starts a field code, so a literal one doubles. It is not itself
    // reserved, so that alone is enough and the path stays unquoted.
    assert_eq!(exec_line("/opt/100%/soar"), "/opt/100%%/soar url %u");
    assert_eq!(
        exec_line("/opt/my apps/soar"),
        "\"/opt/my apps/soar\" url %u"
    );
    // Inside quotes these take a backslash, which the string layer escapes
    // a second time.
    assert_eq!(exec_line("/opt/a\"b/soar"), "\"/opt/a\\\\\"b/soar\" url %u");
    assert_eq!(exec_line("/opt/a$b/soar"), "\"/opt/a\\\\$b/soar\" url %u");
    assert_eq!(exec_line("/opt/a`b/soar"), "\"/opt/a\\\\`b/soar\" url %u");
    assert_eq!(
        exec_line("/opt/a\\b/soar"),
        "\"/opt/a\\\\\\\\b/soar\" url %u"
    );
    // Reserved without needing an escape of its own.
    assert_eq!(exec_line("/opt/a&b/soar"), "\"/opt/a&b/soar\" url %u");
}

#[test]
fn rejects_a_version_that_is_not_there() {
    assert!(validate_spec("ripgrep@").is_err());
    assert!(validate_spec("ripgrep@1.2.3").is_ok());
}

#[test]
fn accepts_the_shapes_a_package_query_can_take() {
    assert_eq!(
        parse("soar://install/ripgrep").unwrap(),
        UrlRequest::Install("ripgrep".into())
    );
    assert_eq!(
        parse("soar://install/bat/bat@0.24.0:bincache").unwrap(),
        UrlRequest::Install("bat/bat@0.24.0:bincache".into())
    );
    assert_eq!(
        parse("soar://install/ripgrep/").unwrap(),
        UrlRequest::Install("ripgrep".into())
    );
}

#[test]
fn rejects_anything_that_could_become_a_flag() {
    for url in [
        "soar://install/--version",
        "soar://install/-y",
        "soar://install/ripgrep --force",
        "soar://install/%2D%2Dforce",
    ] {
        assert!(parse(url).is_err(), "{url} should be rejected");
    }
}

#[test]
fn rejects_shell_and_path_characters() {
    for url in [
        "soar://install/ripgrep;rm -rf /",
        "soar://install/ripgrep$(id)",
        "soar://install/ripgrep`id`",
        "soar://install/../../etc/passwd",
        "soar://install/a/b/c",
        "soar://install/rip grep",
    ] {
        assert!(parse(url).is_err(), "{url} should be rejected");
    }
}

#[test]
fn accepts_the_scheme_in_any_case() {
    for url in [
        "SOAR://install/ripgrep",
        "Soar://install/ripgrep",
        "sOaR://install/ripgrep",
    ] {
        assert_eq!(
            parse(url).unwrap(),
            UrlRequest::Install("ripgrep".into()),
            "{url} should be accepted"
        );
    }
}

#[test]
fn rejects_other_schemes_and_actions() {
    assert!(parse("https://install/ripgrep").is_err());
    assert!(parse("soar://run/ripgrep").is_err());
    assert!(parse("soar://install").is_err());
    assert!(parse("soar://install/").is_err());
}

#[test]
fn rejects_an_overlong_url() {
    let long = format!("soar://install/{}", "a".repeat(600));
    assert!(parse(&long).is_err());
}
