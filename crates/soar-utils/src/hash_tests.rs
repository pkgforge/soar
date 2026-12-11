use std::io::Write;

use tempfile::NamedTempFile;

use super::{calculate_checksum, verify_checksum};

#[test]
fn test_calculate_checksum() {
    let mut file = NamedTempFile::new().unwrap();
    file.write_all(b"hello world\n").unwrap();
    let path = file.path();

    let checksum = calculate_checksum(path).unwrap();
    assert_eq!(
        checksum,
        "dc5a4edb8240b018124052c330270696f96771a63b45250a5c17d3000e823355"
    );
}

#[test]
fn test_verify_checksum_valid() {
    let mut file = NamedTempFile::new().unwrap();
    file.write_all(b"hello world\n").unwrap();
    let path = file.path();

    let result = verify_checksum(
        path,
        "dc5a4edb8240b018124052c330270696f96771a63b45250a5c17d3000e823355",
    )
    .unwrap();
    assert!(result);
}

#[test]
fn test_verify_checksum_invalid() {
    let mut file = NamedTempFile::new().unwrap();
    file.write_all(b"hello world").unwrap();
    let path = file.path();

    let result = verify_checksum(path, "invalid-checksum").unwrap();
    assert!(!result);
}

#[test]
fn test_calculate_checksum_file_not_found() {
    let result = calculate_checksum("/path/to/nonexistent/file");
    assert!(result.is_err());
}

#[test]
fn test_verify_checksum_file_not_found() {
    let result = verify_checksum("/path/to/nonexistent/file", "any-checksum");
    assert!(result.is_err());
}

#[test]
fn test_calculate_checksum_on_directory() {
    let dir = tempfile::tempdir().unwrap();
    let result = calculate_checksum(dir.path());
    assert!(result.is_err());
}
