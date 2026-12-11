use super::*;
use crate::test_utils::with_env;

#[test]
fn test_profile_get_packages_path_default() {
    let profile = Profile {
        root_path: "/test/root".to_string(),
        packages_path: None,
    };

    let path = profile.get_packages_path(false).unwrap();
    assert!(path.ends_with("packages"));
}

#[test]
fn test_profile_get_root_path_env_override() {
    with_env(vec![("SOAR_ROOT", "/custom/root")], || {
        let profile = Profile {
            root_path: "/test/root".to_string(),
            packages_path: None,
        };

        let path = profile.get_root_path(false).unwrap();
        assert_eq!(path, PathBuf::from("/custom/root"));
    });
}
