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
        url_family("https://example.com/downloads/app#top", "unknown").as_deref(),
        Some("example.com.downloads")
    );
}

#[test]
fn a_directory_named_after_the_release_ends_the_family() {
    for (url, version) in [
        ("https://example.com/app/1.2.3/app.AppImage", "1.2.3"),
        ("https://example.com/app/v1.2.3/app.AppImage", "1.2.3"),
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
        (
            "https://github.com/tool-1/releases/releases/download/v1/tool",
            "1",
            "github.com.tool-1.releases",
        ),
        (
            "https://github.com/org/2.0/releases/latest/download/tool",
            "unknown",
            "github.com.org.2.0",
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

    let one = url_family("https://cdn.example.com/1001/tool-1001.AppImage", "1001");
    let two = url_family("https://cdn.example.com/2002/tool-2002.AppImage", "2002");
    assert_eq!(one.as_deref(), Some("cdn.example.com.1001"));
    assert_ne!(one, two);
}

#[test]
fn a_releases_directory_elsewhere_is_not_a_forge_route() {
    let one = url_family(
        "https://cdn.example.com/app/1.2.3/releases/tool-1.2.3.AppImage",
        "1.2.3",
    );
    let two = url_family(
        "https://cdn.example.com/app/1.2.4/releases/tool-1.2.4.AppImage",
        "1.2.4",
    );
    assert_eq!(one.as_deref(), Some("cdn.example.com.app"));
    assert_eq!(one, two);
}

#[test]
fn a_forge_under_a_path_prefix_keeps_its_project() {
    let one = url_family(
        "https://git.example/git/team-1/app/releases/download/v1/tool",
        "1",
    );
    let two = url_family(
        "https://git.example/git/team-1/app/releases/download/v2/tool",
        "2",
    );
    let other = url_family(
        "https://git.example/git/team-2/app/releases/download/v2/tool",
        "2",
    );
    assert_eq!(one.as_deref(), Some("git.example.git.team-1"));
    assert_eq!(one, two);
    assert_ne!(two, other);
}

#[test]
fn a_decorated_version_is_a_release_only_when_it_is_the_package_version() {
    assert_eq!(
        url_family("https://example.com/app/release-v1.2.3/tool", "1.2.3").as_deref(),
        Some("example.com.app")
    );
    assert_eq!(
        url_family("https://example.com/app/release-v1.2.3/tool", "unknown").as_deref(),
        Some("example.com.app.release-v1.2.3")
    );
}

#[test]
fn a_platform_version_does_not_erase_the_project() {
    for (one, two) in [
        (
            "https://cdn.example.com/ubuntu-22.04/alpha/tool-1.0.AppImage",
            "https://cdn.example.com/ubuntu-24.04/beta/tool-2.0.AppImage",
        ),
        (
            "https://cdn.example.com/ubuntu-22.04/stable/tool-1.0.AppImage",
            "https://cdn.example.com/ubuntu-24.04/stable/tool-2.0.AppImage",
        ),
    ] {
        assert_ne!(url_family(one, "1.0"), url_family(two, "2.0"), "{one}");
    }
}

#[test]
fn a_build_id_after_the_release_stays_out_of_the_family() {
    assert_eq!(
        url_family(
            "https://cdn.example.com/app/1.2.3/831/tool-1.2.3.AppImage",
            "1.2.3"
        ),
        url_family(
            "https://cdn.example.com/app/1.2.4/905/tool-1.2.4.AppImage",
            "1.2.4"
        )
    );
}

#[test]
fn a_forge_route_needs_its_whole_shape() {
    let one = url_family(
        "https://cdn.example.com/builds/v1.2.3/linux/releases/download/tool-1.2.3.AppImage",
        "1.2.3",
    );
    let two = url_family(
        "https://cdn.example.com/builds/v1.2.4/linux/releases/download/tool-1.2.4.AppImage",
        "1.2.4",
    );
    assert_eq!(one.as_deref(), Some("cdn.example.com.builds"));
    assert_eq!(one, two);
    assert_eq!(
        url_family(
            "https://github.com/o/r/releases/latest/download/tool",
            "unknown"
        )
        .as_deref(),
        Some("github.com.o.r")
    );
}

#[test]
fn a_lookalike_forge_route_is_not_exempt() {
    for (one, two) in [
        (
            "https://cdn.example.com/app/1.2.3/cache/releases/latest/linux/tool-1.2.3.AppImage",
            "https://cdn.example.com/app/1.2.4/cache/releases/latest/linux/tool-1.2.4.AppImage",
        ),
        (
            "https://cdn.example.com/app/1.2.3/-/releases/x/downloads/more/tool-1.2.3.AppImage",
            "https://cdn.example.com/app/1.2.4/-/releases/x/downloads/more/tool-1.2.4.AppImage",
        ),
    ] {
        let family = url_family(one, "1.2.3");
        assert_eq!(family.as_deref(), Some("cdn.example.com.app"), "{one}");
        assert_eq!(family, url_family(two, "1.2.4"), "{one}");
    }
}

#[test]
fn a_query_keeps_downloads_apart_without_showing_it() {
    let alpha = url_family(
        "https://cdn.example/download?file=alpha.AppImage",
        "unknown",
    )
    .unwrap();
    let beta = url_family("https://cdn.example/download?file=beta.AppImage", "unknown").unwrap();
    assert_ne!(alpha, beta);
    assert!(alpha.starts_with("cdn.example.download-"), "{alpha}");

    let signed = url_family(
        "https://example.com/files/app-1.0.AppImage?token=secret",
        "1.0",
    )
    .unwrap();
    assert!(!signed.contains("secret"), "{signed}");
    assert!(!signed.contains('/'), "{signed}");
}

#[test]
fn a_query_at_the_root_keeps_its_host() {
    let one = url_family("https://one.example?file=/alpha/tool-1.0.AppImage", "1.0").unwrap();
    let two = url_family("https://two.example?file=/beta/tool-2.0.AppImage", "2.0").unwrap();
    assert!(one.starts_with("one.example-"), "{one}");
    assert!(two.starts_with("two.example-"), "{two}");
}

#[test]
fn a_query_that_differs_only_in_case_is_another_download() {
    assert_ne!(
        url_family(
            "https://cdn.example/download?file=Alpha.AppImage",
            "unknown"
        ),
        url_family(
            "https://cdn.example/download?file=alpha.AppImage",
            "unknown"
        )
    );
    assert_eq!(
        url_family("HTTPS://CDN.example/Builds/app-1.0.AppImage", "1.0").as_deref(),
        Some("cdn.example.builds")
    );
}

#[test]
fn a_trailing_slash_before_a_query_is_another_endpoint() {
    assert_ne!(
        url_family(
            "https://cdn.example/download?file=/alpha/tool-1.0.AppImage",
            "1.0"
        ),
        url_family(
            "https://cdn.example/download/?file=/alpha/tool-1.0.AppImage",
            "1.0"
        )
    );
}

#[test]
fn a_dated_snapshot_directory_does_not_erase_the_project() {
    assert_ne!(
        url_family("https://cdn.example/2026.12/alpha/tool-1.0.AppImage", "1.0"),
        url_family("https://cdn.example/2026.12/beta/tool-2.0.AppImage", "2.0")
    );
}
