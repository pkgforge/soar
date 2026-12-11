use super::*;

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
