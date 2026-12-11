use super::*;

#[test]
fn parses_a_direct_feed() {
    assert_eq!(
        UpdateInfo::parse("zsync|https://e.test/App-x86_64.AppImage.zsync"),
        Some(UpdateInfo::Direct {
            url: "https://e.test/App-x86_64.AppImage.zsync".into()
        })
    );
}

#[test]
fn parses_a_forge_feed() {
    assert_eq!(
        UpdateInfo::parse("gh-releases-zsync|probono|AppImages|latest|App*.AppImage.zsync"),
        Some(UpdateInfo::Forge {
            forge: Forge::GitHub,
            repo: "probono/AppImages".into(),
            tag: "latest".into(),
            filename: "App*.AppImage.zsync".into(),
        })
    );
}

#[test]
fn the_tag_keywords_pick_which_releases_count() {
    assert_eq!(release_selection("latest"), (Prerelease::Exclude, None));
    assert_eq!(release_selection(""), (Prerelease::Exclude, None));
    assert_eq!(release_selection("latest-pre"), (Prerelease::Only, None));
    assert_eq!(release_selection("latest-all"), (Prerelease::Include, None));
    // A named tag is taken as it is, prerelease or not, and is matched
    // rather than globbed.
    assert_eq!(
        release_selection("v1.2.3"),
        (Prerelease::Include, Some("v1.2.3"))
    );
    assert_eq!(
        release_selection("v1.0[beta]"),
        (Prerelease::Include, Some("v1.0[beta]"))
    );
}

#[test]
fn a_direct_feed_needs_no_network_to_resolve() {
    let info = UpdateInfo::parse("zsync|https://e.test/a.zsync").unwrap();
    assert_eq!(info.zsync_url().unwrap(), "https://e.test/a.zsync");
}

#[test]
fn version_comes_from_the_filename_before_the_date() {
    assert_eq!(
        version_from_feed(
            Some("Ruffle-2026.8.1-1-anylinux-x86_64.AppImage"),
            Some("Sat, 01 Aug 2026 07:28:36 +0000")
        )
        .as_deref(),
        Some("2026.8.1")
    );
}

#[test]
fn a_nameless_build_falls_back_to_its_date() {
    assert_eq!(
        version_from_feed(
            Some("app.AppImage"),
            Some("Sat, 01 Aug 2026 07:28:36 +0000")
        )
        .as_deref(),
        Some("20260801")
    );
    assert_eq!(version_from_feed(None, None), None);
}

#[test]
fn parses_a_gitea_feed_naming_its_instance() {
    assert_eq!(
        UpdateInfo::parse(
            "gitea-releases-zsync|git.example.com|owner|repo|latest|App*.AppImage.zsync"
        ),
        Some(UpdateInfo::Forge {
            forge: Forge::Gitea {
                instance: "https://git.example.com".into()
            },
            repo: "owner/repo".into(),
            tag: "latest".into(),
            filename: "App*.AppImage.zsync".into(),
        })
    );

    // Forgejo is the same API under another name, and an instance may
    // spell out its scheme.
    assert_eq!(
        UpdateInfo::parse(
            "forgejo-releases-zsync|http://git.example.com/|owner|repo|latest|App*.zsync"
        ),
        Some(UpdateInfo::Forge {
            forge: Forge::Gitea {
                instance: "http://git.example.com".into()
            },
            repo: "owner/repo".into(),
            tag: "latest".into(),
            filename: "App*.zsync".into(),
        })
    );

    // Without an instance there is nothing to ask.
    assert_eq!(
        UpdateInfo::parse("gitea-releases-zsync||owner|repo|latest|App*.zsync"),
        None
    );
    // The project alone, in the shape the other forges use, is one field short.
    assert_eq!(
        UpdateInfo::parse("gitea-releases-zsync|owner|repo|latest|App*.zsync"),
        None
    );
}

#[test]
fn parses_a_codeberg_feed() {
    assert_eq!(
        UpdateInfo::parse("cb-releases-zsync|owner|repo|latest|App*.AppImage.zsync"),
        Some(UpdateInfo::Forge {
            forge: Forge::Codeberg,
            repo: "owner/repo".into(),
            tag: "latest".into(),
            filename: "App*.AppImage.zsync".into(),
        })
    );
}

#[test]
fn unknown_and_malformed_forms_are_not_a_feed() {
    // A form soar does not resolve, rather than one it resolves wrongly.
    assert_eq!(UpdateInfo::parse("gt-releases-zsync|o|r|latest|f"), None);
    assert_eq!(UpdateInfo::parse("gh-releases-zsync|o|r|latest"), None);
    assert_eq!(UpdateInfo::parse("zsync|"), None);
    assert_eq!(UpdateInfo::parse(""), None);
    assert_eq!(UpdateInfo::parse("bittorrent|x"), None);
}
