use super::*;

#[test]
fn forge_release_urls_keep_their_project() {
    let cases = [
        (
            "https://github.com/pkgforge/soar/releases/download/v0.8.1/soar-0.8.1-x86_64-linux",
            "0.8.1",
            "github.com.pkgforge.soar",
        ),
        (
            "https://gitlab.com/user/project/-/releases/v1/downloads/tool",
            "1",
            "gitlab.com.user.project",
        ),
        (
            "https://example.com/foo/bar/baz",
            "unknown",
            "example.com.foo.bar",
        ),
    ];
    for (url, version, family) in cases {
        assert_eq!(url_family(url, version).as_deref(), Some(family), "{url}");
    }
}

#[test]
fn a_new_release_url_keeps_the_family() {
    let old = "https://dl.example.com/builds/beeper-4.2.892-x86_64.AppImage";
    let new = "https://dl.example.com/builds/beeper-4.3.340-x86_64.AppImage";
    assert_eq!(url_family(old, "4.2.892"), url_family(new, "4.3.340"));
    assert_eq!(
        url_family(new, "4.3.340").as_deref(),
        Some("dl.example.com.builds")
    );
}

#[test]
fn the_filename_is_never_part_of_the_family() {
    assert_eq!(
        url_family(
            "http://127.0.0.1:8244/nvim-0.11.4-x86_64.appimage",
            "0.11.4"
        )
        .as_deref(),
        Some("127.0.0.1:8244")
    );
    assert_eq!(
        url_family("https://example.com/downloads/app?token=1#top", "unknown").as_deref(),
        Some("example.com.downloads")
    );
}

#[test]
fn a_directory_named_after_the_release_ends_the_family() {
    for (url, version) in [
        ("https://example.com/app/1.2.3/app.AppImage", "unknown"),
        ("https://example.com/app/v1.2.3/app.AppImage", "unknown"),
        ("https://example.com/app/app-1.2.3/app.AppImage", "1.2.3"),
        (
            "https://example.com/app/release_1.2.3_final/app.AppImage",
            "1.2.3",
        ),
        (
            "https://example.com/app/release-v1.2.3/app.AppImage",
            "1.2.3",
        ),
    ] {
        assert_eq!(
            url_family(url, version).as_deref(),
            Some("example.com.app"),
            "{url}"
        );
    }
}

#[test]
fn a_version_inside_another_word_is_not_a_release() {
    assert_eq!(
        url_family("https://example.com/app1/x/tool-1.AppImage", "1").as_deref(),
        Some("example.com.app1.x")
    );
    assert_eq!(
        url_family("https://example.com/v2api/x/tool-2.AppImage", "2").as_deref(),
        Some("example.com.v2api.x")
    );
}

#[test]
fn a_url_without_a_path_has_no_family() {
    assert_eq!(url_family("https://example.com", "1.0"), None);
    assert_eq!(url_family("ftp://example.com/tool", "1.0"), None);
}

#[test]
fn a_forge_project_is_kept_whatever_its_name() {
    for (url, version, family) in [
        (
            "https://github.com/org/v2/releases/download/v1.0/tool",
            "1.0",
            "github.com.org.v2",
        ),
        (
            "https://github.com/org/tool-1/releases/download/v1/tool",
            "1",
            "github.com.org.tool-1",
        ),
        (
            "https://codeberg.org/org/1.5/releases/download/1.5/tool",
            "1.5",
            "codeberg.org.org.1.5",
        ),
    ] {
        assert_eq!(url_family(url, version).as_deref(), Some(family), "{url}");
    }
}

#[test]
fn a_number_without_a_dot_is_not_a_release() {
    let one = url_family("https://cdn.example.com/1001/tool-1.0.AppImage", "1.0");
    let two = url_family("https://cdn.example.com/2002/tool-2.0.AppImage", "2.0");
    assert_eq!(one.as_deref(), Some("cdn.example.com.1001"));
    assert_ne!(one, two);
}
