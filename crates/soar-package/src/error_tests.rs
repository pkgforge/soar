use std::error::Error as _;

use super::*;

#[test]
fn a_filesystem_error_keeps_its_cause_and_help() {
    let err = PackageError::from(soar_utils::error::FileSystemError::ReadFile {
        path: "/x/y".into(),
        source: std::io::Error::from(std::io::ErrorKind::PermissionDenied),
    });

    assert_eq!(err.to_string(), "Failed to read file '/x/y'");
    assert_eq!(
        err.source().map(ToString::to_string).as_deref(),
        Some("permission denied")
    );
    assert!(err.help().is_some());
    assert_eq!(
        err.code().map(|code| code.to_string()).as_deref(),
        Some("soar_utils::fs::read_file")
    );
}

#[test]
fn a_config_error_keeps_its_own_diagnostic() {
    let err = PackageError::from(soar_config::error::ConfigError::Custom("bad".into()));

    assert_eq!(err.to_string(), "bad");
    assert_eq!(
        err.code().map(|code| code.to_string()).as_deref(),
        Some("soar_config::custom")
    );
}
