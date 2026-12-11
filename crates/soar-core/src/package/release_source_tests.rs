use super::*;

#[test]
fn test_release_source_from_resolved_github() {
    let pkg = ResolvedPackage {
        name: "test".to_string(),
        github: Some("user/repo".to_string()),
        asset_pattern: Some("*.AppImage".to_string()),
        include_prerelease: Some(true),
        ..Default::default()
    };

    let source = ReleaseSource::from_resolved(&pkg).unwrap().unwrap();
    assert_eq!(source.forge, Forge::GitHub);
    assert_eq!(source.repo, "user/repo");
    assert_eq!(source.asset_pattern, "*.AppImage");
    assert_eq!(source.prerelease, Prerelease::Include);
    assert!(source.tag_pattern.is_none());
}

#[test]
fn test_release_source_from_resolved_gitlab() {
    let pkg = ResolvedPackage {
        name: "test".to_string(),
        gitlab: Some("group/project".to_string()),
        asset_pattern: Some("*.tar.gz".to_string()),
        ..Default::default()
    };

    let source = ReleaseSource::from_resolved(&pkg).unwrap().unwrap();
    assert_eq!(source.forge, Forge::GitLab);
    assert_eq!(source.repo, "group/project");
    assert_eq!(source.asset_pattern, "*.tar.gz");
    assert_eq!(source.prerelease, Prerelease::Exclude);
}

#[test]
fn a_codeberg_package_resolves_against_codeberg() {
    let pkg = ResolvedPackage {
        name: "test".to_string(),
        codeberg: Some("user/repo".to_string()),
        asset_pattern: Some("*.AppImage".to_string()),
        ..Default::default()
    };

    let source = ReleaseSource::from_resolved(&pkg).unwrap().unwrap();
    assert_eq!(source.forge, Forge::Codeberg);
    assert_eq!(source.repo, "user/repo");
}

#[test]
fn a_gitea_package_names_its_own_instance() {
    let pkg = ResolvedPackage {
        name: "test".to_string(),
        gitea: Some("https://git.example.com/user/repo".to_string()),
        asset_pattern: Some("*.AppImage".to_string()),
        ..Default::default()
    };

    let source = ReleaseSource::from_resolved(&pkg).unwrap().unwrap();
    assert_eq!(
        source.forge,
        Forge::Gitea {
            instance: "https://git.example.com".to_string()
        }
    );
    assert_eq!(source.repo, "user/repo");
}

#[test]
fn test_release_source_from_resolved_none() {
    let pkg = ResolvedPackage {
        name: "test".to_string(),
        url: Some("https://example.com/file".to_string()),
        ..Default::default()
    };

    assert!(ReleaseSource::from_resolved(&pkg).unwrap().is_none());
}

#[test]
fn test_release_source_requires_asset_pattern() {
    let pkg = ResolvedPackage {
        name: "test".to_string(),
        github: Some("user/repo".to_string()),
        asset_pattern: None, // Missing!
        ..Default::default()
    };

    let err = ReleaseSource::from_resolved(&pkg).unwrap_err().to_string();
    assert!(err.contains("asset_pattern"), "{err}");
}

#[test]
fn a_gitea_package_without_an_instance_says_so() {
    let pkg = ResolvedPackage {
        name: "test".to_string(),
        gitea: Some("owner/repo".to_string()),
        asset_pattern: Some("*.AppImage".to_string()),
        ..Default::default()
    };

    let err = ReleaseSource::from_resolved(&pkg).unwrap_err().to_string();
    assert!(err.contains("repository URL"), "{err}");
}

#[test]
fn a_github_download_names_the_releases_it_came_from() {
    // The tag is percent-encoded in the path, as one carrying build
    // metadata has to be.
    let source = ReleaseSource::from_download_url(
        "https://github.com/owner/repo/releases/download/\
             1.2.3-abcdef%402026-04-01_1775061744/\
             tool-1.2.3-abcdef-linux-x86_64.AppImage",
    )
    .unwrap();
    assert_eq!(source.forge, Forge::GitHub);
    assert_eq!(source.repo, "owner/repo");
    assert_eq!(source.asset_pattern, "tool-*-linux-x86_64.AppImage");
}

#[test]
fn a_gitea_download_names_the_instance_it_came_from() {
    let source = ReleaseSource::from_download_url(
        "https://git.example.com/owner/repo/releases/download/v1.2.3/tool-1.2.3-x86_64.AppImage",
    )
    .unwrap();
    assert_eq!(
        source.forge,
        Forge::Gitea {
            instance: "https://git.example.com".to_string()
        }
    );
    assert_eq!(source.repo, "owner/repo");
    assert_eq!(source.asset_pattern, "tool-*-x86_64.AppImage");

    let codeberg = ReleaseSource::from_download_url(
        "https://codeberg.org/owner/repo/releases/download/v1.0/tool-1.0-x86_64.AppImage",
    )
    .unwrap();
    assert_eq!(codeberg.forge, Forge::Codeberg);
}

#[test]
fn a_version_is_asked_for_both_ways_publishers_spell_it() {
    assert_eq!(alternate_spelling("1.2.3"), "v1.2.3");
    assert_eq!(alternate_spelling("v1.2.3"), "1.2.3");
    assert_eq!(alternate_spelling("nightly"), "vnightly");
}

#[test]
fn a_gitea_instance_keeps_its_port_and_path() {
    let source = ReleaseSource::from_download_url(
        "https://git.example.com:3000/o/r/releases/download/v1.2.3/tool-1.2.3-x86_64.AppImage",
    )
    .unwrap();
    assert_eq!(
        source.forge,
        Forge::Gitea {
            instance: "https://git.example.com:3000".to_string()
        }
    );
    assert_eq!(source.repo, "o/r");

    let prefixed = ReleaseSource::from_download_url(
        "https://example.com/git/o/r/releases/download/v1.2.3/tool-1.2.3-x86_64.AppImage",
    )
    .unwrap();
    assert_eq!(
        prefixed.forge,
        Forge::Gitea {
            instance: "https://example.com/git".to_string()
        }
    );
    assert_eq!(prefixed.repo, "o/r");

    // A host soar knows serves its projects at the root, so a prefix
    // means the URL is something else.
    assert!(
        ReleaseSource::from_download_url(
            "https://github.com/x/o/r/releases/download/v1/tool.AppImage"
        )
        .is_none()
    );
}

#[test]
fn the_version_comes_out_of_the_asset_name() {
    // The tag carries build metadata the asset does not.
    assert_eq!(
        asset_glob(
            "1.2.3-1@2026-08-01_1785586116",
            "tool-1.2.3-1-linux-x86_64.AppImage"
        ),
        "tool-*-linux-x86_64.AppImage"
    );
    // A tag the asset spells without its `v`.
    assert_eq!(
        asset_glob("v1.2.3", "tool-1.2.3-x86_64-unknown-linux-musl.tar.gz"),
        "tool-*-x86_64-unknown-linux-musl.tar.gz"
    );
    // Nothing of the tag in the name leaves the name alone.
    assert_eq!(
        asset_glob("nightly", "tool-x86_64.AppImage"),
        "tool-x86_64.AppImage"
    );
}

#[test]
fn an_installed_url_is_accepted_only_by_its_own_source() {
    let mut source = ReleaseSource::new(Forge::GitHub, "cli/cli", "gh_*_linux_{arch}.tar.gz");
    source.arch_map = Some(HashMap::from([("x86_64".to_string(), "amd64".to_string())]));
    let url = "https://github.com/cli/cli/releases/download/v2.40.0/gh_2.40.0_linux_amd64.tar.gz";
    if std::env::consts::ARCH == "x86_64" {
        assert!(source.accepts_download_url(url));
    }

    let source = ReleaseSource::new(Forge::GitHub, "Cli/CLI", "gh_*_linux_amd64.tar.gz");
    assert!(source.accepts_download_url(url));

    let other_repo = ReleaseSource::new(Forge::GitHub, "cli/other", "gh_*_linux_amd64.tar.gz");
    assert!(!other_repo.accepts_download_url(url));

    let other_forge = ReleaseSource::new(Forge::Codeberg, "cli/cli", "gh_*_linux_amd64.tar.gz");
    assert!(!other_forge.accepts_download_url(url));

    let other_asset = ReleaseSource::new(Forge::GitHub, "cli/cli", "gh_*_linux_arm64.tar.gz");
    assert!(!other_asset.accepts_download_url(url));

    let mut tagged = source.clone();
    tagged.tag_pattern = Some("v3*".to_string());
    assert!(!tagged.accepts_download_url(url));
    tagged.tag_pattern = Some("v2*".to_string());
    assert!(tagged.accepts_download_url(url));

    assert!(!source.accepts_download_url("https://example.com/gh_2.40.0_linux_amd64.tar.gz"));
}

#[test]
fn a_url_no_forge_publishes_releases_for_answers_nothing() {
    assert!(ReleaseSource::from_download_url("https://example.com/app.AppImage").is_none());
    assert!(
        ReleaseSource::from_download_url(
            "https://github.com/owner/repo/archive/refs/tags/v1.0.tar.gz"
        )
        .is_none()
    );
}
