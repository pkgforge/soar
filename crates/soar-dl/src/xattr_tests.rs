use super::*;

fn resume(downloaded: u64, total: u64, etag: Option<&str>) -> ResumeInfo {
    ResumeInfo {
        downloaded,
        total,
        etag: etag.map(String::from),
        last_modified: None,
        segments: None,
    }
}

#[test]
fn descriptor_marker_follows_open_file_and_is_cleared_on_finish() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("partial");
    let moved = dir.path().join("moved");
    std::fs::write(&path, b"data").unwrap();
    let file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
    if let Err(err) = write_resume_file(&file, &resume(0, 4, None)) {
        assert_eq!(
            err.kind(),
            std::io::ErrorKind::Unsupported,
            "descriptor resume write failed: {err}"
        );
        eprintln!("skipping: filesystem lacks user xattrs");
        return;
    }
    std::fs::rename(&path, &moved).unwrap();
    std::fs::write(&path, b"replacement").unwrap();
    finish_resume(&file).unwrap();
    assert!(read_resume(&moved).is_none());
    assert_eq!(std::fs::read(&path).unwrap(), b"replacement");
    assert_eq!(std::fs::read(&moved).unwrap(), b"data");
    finish_resume(&file).unwrap();
}

#[test]
fn stale_resume_state_is_discarded() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("partial");
    std::fs::write(&path, b"abc").unwrap();
    if write_resume(&path, &resume(1, 10, None)).is_err() {
        eprintln!("skipping: filesystem lacks user xattrs");
        return;
    }
    assert!(read_usable_resume(&path).is_some());

    for stale in [
        resume(1000, 2000, None),
        resume(3, 2, None),
        resume(1, 10, Some("bad\netag")),
    ] {
        write_resume(&path, &stale).unwrap();
        assert!(read_usable_resume(&path).is_none(), "{stale:?}");
        assert!(read_resume(&path).is_none(), "stale state kept: {stale:?}");
    }
}
