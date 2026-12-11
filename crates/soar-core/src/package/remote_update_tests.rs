use super::*;

#[test]
fn test_is_valid_download_url() {
    // Valid URLs
    assert!(is_valid_download_url("https://example.com/file.AppImage"));
    assert!(is_valid_download_url("http://example.com/file"));
    assert!(is_valid_download_url(
        "https://github.com/user/repo/releases/download/v1.0/app.zip"
    ));

    // Invalid URLs
    assert!(!is_valid_download_url("")); // empty
    assert!(!is_valid_download_url("   ")); // whitespace only
    assert!(!is_valid_download_url("https://")); // no host
    assert!(!is_valid_download_url("https://?query=1")); // no host
    assert!(!is_valid_download_url("not-a-url")); // no protocol
    assert!(!is_valid_download_url("ftp://example.com/file")); // wrong protocol
    assert!(!is_valid_download_url("file:///path/to/file")); // file protocol
}
