use super::*;

#[test]
fn test_download_error_invalid_url() {
    let err = DownloadError::InvalidUrl {
        url: "invalid".to_string(),
        source: url::ParseError::RelativeUrlWithoutBase,
    };
    let msg = format!("{}", err);
    assert!(msg.contains("Invalid URL"));
    assert!(msg.contains("invalid"));
}

#[test]
fn test_download_error_http_error() {
    let err = DownloadError::HttpError {
        status: 404,
        url: "https://example.com/notfound".to_string(),
    };
    let msg = format!("{}", err);
    assert!(msg.contains("HTTP 404"));
    assert!(msg.contains("https://example.com/notfound"));
}

#[test]
fn test_download_error_no_match() {
    let err = DownloadError::NoMatch {
        available: vec!["file1.zip".to_string(), "file2.tar.gz".to_string()],
    };
    let msg = format!("{}", err);
    assert!(msg.contains("No matching assets found"));
}

#[test]
fn test_download_error_layer_not_found() {
    let err = DownloadError::LayerNotFound;
    let msg = format!("{}", err);
    assert_eq!(msg, "Layer not found");
}

#[test]
fn test_download_error_invalid_response() {
    let err = DownloadError::InvalidResponse;
    let msg = format!("{}", err);
    assert_eq!(msg, "Invalid response from server");
}

#[test]
fn test_download_error_no_filename() {
    let err = DownloadError::NoFilename;
    let msg = format!("{}", err);
    assert_eq!(msg, "File name could not be determined");
}

#[test]
fn test_download_error_resume_mismatch() {
    let err = DownloadError::ResumeMismatch;
    let msg = format!("{}", err);
    assert_eq!(msg, "Resume metadata mismatch");
}

#[test]
fn test_download_error_multiple() {
    let err = DownloadError::Multiple {
        errors: vec!["Error 1".to_string(), "Error 2".to_string()],
        transient: false,
    };
    let msg = format!("{}", err);
    assert_eq!(msg, "Error 1; Error 2");
}

#[test]
fn test_download_error_io() {
    let io_err = std::io::Error::new(std::io::ErrorKind::NotFound, "file not found");
    let err = DownloadError::Io(io_err);
    let msg = format!("{}", err);
    assert!(msg.contains("file not found"));
}

#[test]
fn test_download_error_debug() {
    let err = DownloadError::LayerNotFound;
    let debug = format!("{:?}", err);
    assert!(debug.contains("LayerNotFound"));
}

#[test]
fn a_refused_request_is_an_http_error() {
    let err = DownloadError::request("https://ghcr.io/v2/x", ureq::Error::StatusCode(404));
    assert!(matches!(
        err,
        DownloadError::HttpError {
            status: 404,
            ..
        }
    ));
    assert!(!err.is_transient());

    let err = DownloadError::request("https://ghcr.io/v2/x", ureq::Error::ConnectionFailed);
    assert!(matches!(err, DownloadError::Network { .. }));
    assert!(err.is_transient());
}

#[test]
fn transient_statuses_are_retried() {
    for (status, transient) in [
        (429, true),
        (500, true),
        (503, true),
        (403, false),
        (416, false),
    ] {
        let err = DownloadError::HttpError {
            status,
            url: String::new(),
        };
        assert_eq!(err.is_transient(), transient, "status {status}");
    }
}

#[test]
fn a_failed_body_read_is_transient() {
    let stalled = DownloadError::Io(ureq::Error::ConnectionFailed.into_io());
    assert!(stalled.is_transient());

    let reset = std::io::Error::from(std::io::ErrorKind::ConnectionReset);
    assert!(DownloadError::Io(reset).is_transient());

    let disk = std::io::Error::from(std::io::ErrorKind::StorageFull);
    assert!(!DownloadError::Io(disk).is_transient());
}

#[test]
fn invalid_json_carries_its_cause() {
    let cause = serde_json::from_str::<serde_json::Value>("{\"layers\": [").unwrap_err();
    let msg = DownloadError::json("https://ghcr.io/v2/m", &cause).to_string();
    assert!(msg.contains("https://ghcr.io/v2/m"), "{msg}");
    assert!(msg.contains("EOF"), "{msg}");
}

#[test]
fn a_failed_lookup_names_the_host() {
    let err = ureq::Error::Io(std::io::Error::other(
        "failed to lookup address information: Try again",
    ));
    assert_eq!(
        DownloadError::request("https://api.github.com/repos/o/r/releases", err).to_string(),
        "could not resolve api.github.com (Try again); check your DNS settings"
    );
    assert_eq!(
        describe_request_error(&ureq::Error::HostNotFound, "https://codeberg.org/api"),
        "could not resolve codeberg.org (no address found); check your DNS settings"
    );
    assert_eq!(
        describe_request_error(&ureq::Error::ConnectionFailed, "https://codeberg.org"),
        "connection failed"
    );
}

#[test]
fn test_error_source_chain() {
    let err = DownloadError::InvalidUrl {
        url: "invalid".to_string(),
        source: url::ParseError::RelativeUrlWithoutBase,
    };

    // Check that we can get the source
    assert!(std::error::Error::source(&err).is_some());
}
