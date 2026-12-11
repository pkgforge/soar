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
