use std::io;

use super::*;

#[test]
fn test_bytes_error_display() {
    let error = BytesError::ParseFailed {
        input: "test".to_string(),
        reason: "invalid".to_string(),
    };
    assert_eq!(
        error.to_string(),
        "Failed to parse 'test' as bytes: invalid"
    );
}

#[test]
fn test_hash_error_display_and_source() {
    let io_error = io::Error::new(io::ErrorKind::NotFound, "file not found");
    let error = HashError::ReadFailed {
        path: PathBuf::from("/test"),
        source: io_error,
    };
    assert_eq!(error.to_string(), "Failed to read file '/test'");
}

#[test]
fn test_path_error_display() {
    let empty_error = PathError::Empty;
    assert_eq!(empty_error.to_string(), "Path is empty");

    let missing_env_var_error = PathError::MissingEnvVar {
        var: "VAR".to_string(),
        input: "$VAR".to_string(),
    };
    assert_eq!(
        missing_env_var_error.to_string(),
        "Environment variable 'VAR' not set in '$VAR'"
    );

    let unclosed_variable_error = PathError::UnclosedVariable {
        input: "${VAR".to_string(),
    };
    assert_eq!(
        unclosed_variable_error.to_string(),
        "Unclosed variable expression starting at '${VAR'"
    );
}

#[test]
fn test_file_system_error_display() {
    let io_error = io::Error::new(io::ErrorKind::PermissionDenied, "permission denied");
    let file_error = FileSystemError::ReadFile {
        path: PathBuf::from("/file"),
        source: io_error,
    };
    assert_eq!(file_error.to_string(), "Failed to read file '/file'");

    let not_a_dir_error = FileSystemError::NotADirectory {
        path: PathBuf::from("/path"),
    };
    assert_eq!(not_a_dir_error.to_string(), "'/path' is not a directory");
}
