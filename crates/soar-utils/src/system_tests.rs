use super::*;

struct AlwaysNone;
impl UsernameSource for AlwaysNone {
    fn env_var(&self, _: &str) -> Option<String> {
        None
    }

    fn uid_name(&self) -> Option<String> {
        None
    }
}

#[test]
fn test_platform() {
    #[cfg(target_arch = "x86_64")]
    #[cfg(target_os = "linux")]
    assert_eq!(platform(), "x86_64-linux");

    #[cfg(target_arch = "aarch64")]
    #[cfg(target_os = "linux")]
    assert_eq!(platform(), "aarch64-linux");
}

#[test]
fn test_returns_none_when_all_sources_missing() {
    assert_eq!(get_username_with(&AlwaysNone), None);
}

#[test]
fn test_empty_env_falls_through_to_logname() {
    struct EmptyUser;
    impl UsernameSource for EmptyUser {
        fn env_var(&self, key: &str) -> Option<String> {
            match key {
                "USER" => Some(String::new()),
                "LOGNAME" => Some("logger".to_string()),
                _ => None,
            }
        }

        fn uid_name(&self) -> Option<String> {
            None
        }
    }
    assert_eq!(get_username_with(&EmptyUser), Some("logger".to_string()));
}

#[test]
fn test_uid_is_preferred_over_spoofed_env() {
    struct Spoofed;
    impl UsernameSource for Spoofed {
        fn env_var(&self, _: &str) -> Option<String> {
            Some("spoofed".to_string())
        }

        fn uid_name(&self) -> Option<String> {
            Some("real".to_string())
        }
    }
    assert_eq!(get_username_with(&Spoofed), Some("real".to_string()));
}
