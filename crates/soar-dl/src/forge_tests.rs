use super::*;

#[test]
fn only_a_declared_https_instance_is_sent_a_token() {
    set_instance_token_vars(HashMap::from([
        ("git.example.com".to_string(), "EXAMPLE_TOKEN".to_string()),
        (
            "git.example.com:3000".to_string(),
            "PORTED_TOKEN".to_string(),
        ),
    ]));

    assert_eq!(
        instance_token_var("https://git.example.com").as_deref(),
        Some("EXAMPLE_TOKEN")
    );
    assert_eq!(
        instance_token_var("https://GIT.example.com/gitea").as_deref(),
        Some("EXAMPLE_TOKEN")
    );
    assert_eq!(
        instance_token_var("https://git.example.com:3000").as_deref(),
        Some("PORTED_TOKEN")
    );
    // A host nobody declared, which is what a download URL names.
    assert_eq!(instance_token_var("https://evil.test"), None);
    // The same host, but in the clear.
    assert_eq!(instance_token_var("http://git.example.com"), None);
    // A port turns it into a different host.
    assert_eq!(instance_token_var("https://git.example.com:8443"), None);

    set_instance_token_vars(HashMap::new());
    assert_eq!(instance_token_var("https://git.example.com"), None);
}

#[test]
fn a_forge_names_itself_by_what_the_user_wrote() {
    assert_eq!(Forge::GitHub.to_string(), "GitHub");
    assert_eq!(Forge::Codeberg.to_string(), "Codeberg");
    assert_eq!(
        Forge::Gitea {
            instance: "https://git.example.com".into()
        }
        .to_string(),
        "https://git.example.com"
    );
}

#[test]
fn an_asset_checksum_is_found_by_any_spelling_of_its_url() {
    let release = r#"{"tag_name": "V1.0@2026", "assets": [
        {"name": "Tool-Linux", "digest": "sha256:AB12"},
        {"name": "old", "digest": null}
    ]}"#;

    for body in [release.to_owned(), format!("[{release}]")] {
        let checksums = AssetChecksums::from_response("Owner/Repo", &body);
        let get = |path: &str| checksums.get(&format!("https://github.com/{path}"));
        assert_eq!(
            get("Owner/Repo/releases/download/V1.0%402026/Tool-Linux"),
            Some("ab12")
        );
        assert_eq!(
            get("owner/repo/releases/download/V1.0@2026/tool-linux"),
            Some("ab12")
        );
        // A tag in another letter case is another release.
        assert_eq!(
            get("owner/repo/releases/download/v1.0@2026/tool-linux"),
            None
        );
        assert_eq!(get("owner/repo/releases/download/V1.0@2026/old"), None);
        let covers = |path: &str| {
            let url = format!("https://github.com/{path}");
            checksums.covers(&GithubAsset::from_url(&url).unwrap())
        };
        assert!(covers("owner/repo/releases/download/V1.0@2026/old"));
        assert!(!covers("owner/repo/releases/download/V0.9/old"));
        assert!(!covers("owner/other/releases/download/V1.0@2026/old"));
    }
}

#[test]
fn a_release_asset_url_names_its_project_and_tag() {
    let of =
        |url| GithubAsset::from_url(url).map(|a| format!("{} {} {}", a.project, a.tag, a.name));
    assert_eq!(
        of("https://github.com/o/r/releases/download/1.0%402026/tool").as_deref(),
        Some("o/r 1.0@2026 tool")
    );
    assert_eq!(
        of("https://github.com/o/r/releases/download/deploy/v1.0/tool").as_deref(),
        Some("o/r deploy/v1.0 tool")
    );
    assert_eq!(
        of("https://github.com/o/r/releases/download/1/tool?a=b/c#download").as_deref(),
        Some("o/r 1 tool")
    );
    assert_eq!(of("https://github.com/o/r/raw/main/tool"), None);
    assert_eq!(of("https://example.com/o/r/releases/download/1/tool"), None);
}
