use ureq::http::HeaderValue;

use super::*;

#[test]
fn test_filename_from_url_simple() {
    assert_eq!(
        filename_from_url("https://example.com/file.txt"),
        Some("file.txt".to_string())
    );
    assert_eq!(
        filename_from_url("https://example.com/path/to/archive.tar.gz"),
        Some("archive.tar.gz".to_string())
    );
}

#[test]
fn test_filename_from_url_trailing_slash() {
    assert_eq!(filename_from_url("https://example.com/path/"), None);
    assert_eq!(filename_from_url("https://example.com/"), None);
}

#[test]
fn test_filename_from_url_no_path() {
    assert_eq!(filename_from_url("https://example.com"), None);
}

#[test]
fn test_filename_from_url_invalid() {
    assert_eq!(filename_from_url("not a url"), None);
    assert_eq!(filename_from_url(""), None);
}

#[test]
fn test_filename_from_url_percent_encoded() {
    assert_eq!(
        filename_from_url("https://example.com/hello%20world.txt"),
        Some("hello world.txt".to_string())
    );
    assert_eq!(
        filename_from_url("https://example.com/file%2Bname.tar.gz"),
        Some("file+name.tar.gz".to_string())
    );
}

#[test]
fn an_encoded_separator_in_a_url_cannot_leave_the_directory() {
    for (url, name) in [
        ("https://example.com/x/..%2F..%2Fescaped", Some("escaped")),
        ("https://example.com/%2Fetc%2Fpasswd", Some("passwd")),
        ("https://example.com/..%5C..%5Cescaped", Some("escaped")),
        ("https://example.com/dir%2F..", None),
        ("https://example.com/dir%2F", None),
        ("https://example.com/file%00.txt", None),
    ] {
        assert_eq!(filename_from_url(url).as_deref(), name, "{url}");
    }
}

#[test]
fn test_filename_from_url_query_params() {
    assert_eq!(
        filename_from_url("https://example.com/file.txt?version=1"),
        Some("file.txt".to_string())
    );
}

#[test]
fn test_filename_from_url_fragment() {
    assert_eq!(
        filename_from_url("https://example.com/file.txt#section"),
        Some("file.txt".to_string())
    );
}

#[test]
fn test_filename_from_header_simple() {
    let header = HeaderValue::from_static("attachment; filename=\"example.txt\"");
    assert_eq!(
        filename_from_header(&header),
        Some("example.txt".to_string())
    );
}

#[test]
fn test_filename_from_header_no_quotes() {
    let header = HeaderValue::from_static("attachment; filename=example.txt");
    assert_eq!(
        filename_from_header(&header),
        Some("example.txt".to_string())
    );
}

#[test]
fn test_filename_from_header_with_path() {
    let header = HeaderValue::from_static("attachment; filename=\"/path/to/file.txt\"");
    assert_eq!(filename_from_header(&header), Some("file.txt".to_string()));

    let header = HeaderValue::from_static("attachment; filename=\"path\\to\\file.txt\"");
    assert_eq!(filename_from_header(&header), Some("file.txt".to_string()));
}

#[test]
fn test_filename_from_header_multiple_params() {
    let header = HeaderValue::from_static("inline; name=value; filename=\"test.pdf\"; size=1024");
    assert_eq!(filename_from_header(&header), Some("test.pdf".to_string()));
}

#[test]
fn test_filename_from_header_no_filename() {
    let header = HeaderValue::from_static("attachment");
    assert_eq!(filename_from_header(&header), None);

    let header = HeaderValue::from_static("inline; name=value");
    assert_eq!(filename_from_header(&header), None);
}

#[test]
fn test_filename_from_header_rejects_names_that_are_not_files() {
    for header in [
        "attachment; filename=\"\"",
        "attachment; filename=\"..\"",
        "attachment; filename=\"a/..\"",
        "attachment; filename=\".\"",
    ] {
        let header = HeaderValue::from_str(header).unwrap();
        assert_eq!(filename_from_header(&header), None, "{header:?}");
    }
}

#[test]
fn test_filename_from_header_prefers_extended_name() {
    let header = HeaderValue::from_static(
        "attachment; filename=\"fallback.txt\"; filename*=UTF-8''real%20name.txt",
    );
    assert_eq!(
        filename_from_header(&header),
        Some("real name.txt".to_string())
    );

    let header = HeaderValue::from_static("attachment; FileName=\"Mixed.txt\"");
    assert_eq!(filename_from_header(&header), Some("Mixed.txt".to_string()));

    let header = HeaderValue::from_static("attachment; filename*=UTF-8''..%2F..%2Fevil");
    assert_eq!(filename_from_header(&header), Some("evil".to_string()));
}

#[test]
fn test_open_output_refuses_a_planted_symlink() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("target");
    let output = dir.path().join("output");
    std::os::unix::fs::symlink(&target, &output).unwrap();

    assert!(open_output(&output, None).is_err());
    assert!(!target.exists(), "the symlink was followed");

    std::fs::write(&target, b"keep").unwrap();
    assert!(open_output(&output, None).is_err());
    assert!(open_output(&output, Some(0)).is_err());
    assert_eq!(std::fs::read(&target).unwrap(), b"keep");
}

#[test]
fn test_open_output_rejects_resume_past_end() {
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("output");
    std::fs::write(&output, b"abcdef").unwrap();

    assert!(matches!(
        open_output(&output, Some(100)),
        Err(DownloadError::ResumeMismatch)
    ));
    assert_eq!(std::fs::read(&output).unwrap(), b"abcdef");

    open_output(&output, Some(3)).unwrap();
    assert_eq!(std::fs::read(&output).unwrap(), b"abc");
}

#[test]
fn test_resolve_output_path_stdout() {
    let result = resolve_output_path(Some("-"), None, None).unwrap();
    assert_eq!(result, PathBuf::from("-"));
}

#[test]
fn test_resolve_output_path_trailing_slash() {
    let result = resolve_output_path(
        Some("downloads/"),
        Some("from_url.txt".into()),
        Some("from_header.txt".into()),
    )
    .unwrap();
    assert_eq!(result, PathBuf::from("downloads/from_header.txt"));
}

#[test]
fn test_resolve_output_path_trailing_slash_no_header() {
    let result =
        resolve_output_path(Some("downloads/"), Some("from_url.txt".into()), None).unwrap();
    assert_eq!(result, PathBuf::from("downloads/from_url.txt"));
}

#[test]
fn test_resolve_output_path_trailing_slash_no_filenames() {
    let result = resolve_output_path(Some("downloads/"), None, None);
    assert!(matches!(result, Err(DownloadError::NoFilename)));
}

#[test]
fn test_resolve_output_path_explicit_file() {
    let result = resolve_output_path(
        Some("output.txt"),
        Some("url.txt".into()),
        Some("header.txt".into()),
    )
    .unwrap();
    assert_eq!(result, PathBuf::from("output.txt"));
}

#[test]
fn test_resolve_output_path_none_uses_header() {
    let result = resolve_output_path(
        None,
        Some("from_url.txt".into()),
        Some("from_header.txt".into()),
    )
    .unwrap();
    assert_eq!(result, PathBuf::from("from_header.txt"));
}

#[test]
fn test_resolve_output_path_none_uses_url() {
    let result = resolve_output_path(None, Some("from_url.txt".into()), None).unwrap();
    assert_eq!(result, PathBuf::from("from_url.txt"));
}

#[test]
fn test_resolve_output_path_none_no_filenames() {
    let result = resolve_output_path(None, None, None);
    assert!(matches!(result, Err(DownloadError::NoFilename)));
}
