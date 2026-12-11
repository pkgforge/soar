use super::*;

fn assets(names: &[&str]) -> Vec<(String, String)> {
    names
        .iter()
        .map(|n| ((*n).to_owned(), format!("https://example.com/{n}")))
        .collect()
}

#[test]
fn picks_the_one_matching_asset() {
    let found = assets(&[
        "app-x86_64.AppImage",
        "app-x86_64.AppImage.zsync",
        "app-aarch64.AppImage",
    ]);
    assert_eq!(
        pick_asset(&found, "*x86_64*.appimage"),
        Ok("https://example.com/app-x86_64.AppImage")
    );
    assert!(pick_asset(&found, "*riscv64*").is_err());
    assert!(pick_asset(&found, "app-*.appimage").is_err());
}

#[test]
fn sidecars() {
    for name in [
        "a.sig",
        "a.asc",
        "a.zsync",
        "a.sha256",
        "a.sha256sum",
        "SHA256SUMS.txt",
        "a.sbom.json",
    ] {
        assert!(is_sidecar(name), "{name}");
    }
    for name in ["a.tar.gz", "a.AppImage", "shasum-x86_64"] {
        assert!(!is_sidecar(name), "{name}");
    }
}

#[test]
fn tags_match_whole() {
    let tag = whole(r"v?(\d[^@]*)(?:@.*)?").unwrap();
    let version = |t: &str| tag.captures(t).map(|c| c[1].to_owned());
    assert_eq!(version("v1.2.0"), Some("1.2.0".to_owned()));
    assert_eq!(version("1.2.0@2026-01-01_17"), Some("1.2.0".to_owned()));
    assert_eq!(version("nightly"), None);
    assert_eq!(version("xv1.2"), None);
}

#[test]
fn reads_the_default_branch_from_a_ref_advertisement() {
    let line = |text: &str| format!("{:04x}{text}", text.len() + 4);
    let head = "1111111111111111111111111111111111111111";
    let main = "2222222222222222222222222222222222222222";
    let with_head = format!(
        "{}0000{}{}0000",
        line("# service=git-upload-pack\n"),
        line(&format!(
            "{head} HEAD\0multi_ack symref=HEAD:refs/heads/main\n"
        )),
        line(&format!("{main} refs/heads/main\n")),
    );
    assert_eq!(head_of(with_head.as_bytes()), Some(head.to_owned()));
    let symref_only = format!(
        "{}{}",
        line(&format!(
            "{main} refs/heads/main\0symref=HEAD:refs/heads/main\n"
        )),
        "0000"
    );
    assert_eq!(head_of(symref_only.as_bytes()), Some(main.to_owned()));
    assert_eq!(head_of(b"zzzz"), None);
}

#[test]
fn raw_urls_by_forge() {
    assert_eq!(
        raw_urls("https://github.com/o/r", "abc", "LICENSE"),
        ["https://raw.githubusercontent.com/o/r/abc/LICENSE"]
    );
    let other = raw_urls(
        "https://invent.kde.org/graphics/kolourpaint.git",
        "abc",
        "COPYING",
    );
    assert_eq!(
        other[0],
        "https://invent.kde.org/graphics/kolourpaint/-/raw/abc/COPYING"
    );
    assert_eq!(
        other[1],
        "https://invent.kde.org/graphics/kolourpaint/raw/commit/abc/COPYING"
    );
}

#[test]
fn a_version_names_one_file() {
    assert!(is_file_name("1.2.0"));
    assert!(is_file_name("2024-01-01_1"));
    for bad in ["", ".", "..", "../../outside", "a/b", "/etc"] {
        assert!(!is_file_name(bad), "{bad}");
    }
}

#[test]
fn a_rate_limit_is_marked_only_for_github() {
    let limited = "http status: 429";
    assert!(
        refused("https://github.com/a/b/releases/download/v1/x", &limited)
            .starts_with(RATE_LIMITED)
    );
    assert!(
        refused("https://raw.githubusercontent.com/a/b/c/LICENSE", &limited)
            .starts_with(RATE_LIMITED)
    );
    assert!(!refused("https://example.org/x", &limited).contains(RATE_LIMITED));
    assert!(
        !refused("https://mirror.example/github.com/releases", &limited).contains(RATE_LIMITED)
    );
    assert!(!refused("https://notgithub.com/x", &limited).contains(RATE_LIMITED));
    assert!(refused("https://api.github.com/repos/a/b", &limited).contains(RATE_LIMITED));
    assert!(!refused("https://github.com/a/b", &"http status: 404").contains(RATE_LIMITED));
}
