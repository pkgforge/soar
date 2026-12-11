use super::*;

#[test]
fn a_repository_opt_out_needs_no_pubkey() {
    assert!(!requires_pubkey(Some(true), Some(false)));
    assert!(requires_pubkey(Some(true), None));
    assert!(requires_pubkey(None, Some(true)));
    assert!(!requires_pubkey(None, None));
    assert!(!requires_pubkey(Some(false), Some(true)));
}

#[test]
fn get_path_rejects_an_unsafe_name() {
    for name in ["..", "a/b", ""] {
        let repo = Repository {
            name: name.to_string(),
            url: "https://example.com".to_string(),
            desktop_integration: None,
            pubkey: None,
            enabled: Some(true),
            signature_verification: None,
            sync_interval: None,
        };
        assert!(
            matches!(repo.get_path(), Err(ConfigError::InvalidRepositoryName(_))),
            "{name:?}"
        );
    }
}

#[test]
fn test_repository_is_enabled() {
    let repo = Repository {
        name: "test".to_string(),
        url: "https://example.com".to_string(),
        desktop_integration: None,
        pubkey: None,
        enabled: Some(true),
        signature_verification: None,
        sync_interval: None,
    };

    assert!(repo.is_enabled());

    let disabled = Repository {
        enabled: Some(false),
        ..repo.clone()
    };
    assert!(!disabled.is_enabled());

    let default = Repository {
        enabled: None,
        ..repo
    };
    assert!(default.is_enabled());
}

#[test]
fn test_repository_sync_interval() {
    let repo = Repository {
        name: "test".to_string(),
        url: "https://example.com".to_string(),
        desktop_integration: None,
        pubkey: None,
        enabled: Some(true),
        signature_verification: None,
        sync_interval: Some("always".to_string()),
    };

    assert_eq!(repo.sync_interval(), 0);
}
