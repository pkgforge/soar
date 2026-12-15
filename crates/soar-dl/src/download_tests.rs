use std::io::Write;

use super::*;
use crate::xattr::write_resume;

fn temp_with(contents: &[u8]) -> tempfile::NamedTempFile {
    let mut f = tempfile::NamedTempFile::new().unwrap();
    f.write_all(contents).unwrap();
    f.flush().unwrap();
    f
}

#[test]
fn verify_checksum_ok_when_absent_or_matching() {
    let f = temp_with(b"hello soar");
    let expected = soar_utils::hash::calculate_checksum(f.path()).unwrap();

    let dl = Download::new("https://example.com/x");
    assert!(dl.verify_checksum(f.path()).is_ok());

    let dl = Download::new("https://example.com/x").checksum(expected.to_uppercase());
    assert!(dl.verify_checksum(f.path()).is_ok());
}

fn body() -> Vec<u8> {
    (0..20_000u32).map(|i| (i % 251) as u8).collect()
}

#[test]
fn skip_without_checksum_redownloads_a_partial_file() {
    let base = crate::test_server::serve(vec![("/file".into(), body())]);
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("file");
    std::fs::write(&out, &body()[..5_000]).unwrap();

    Download::new(format!("{base}/file"))
        .output(out.to_string_lossy())
        .overwrite(OverwriteMode::Skip)
        .execute()
        .unwrap();
    assert_eq!(std::fs::read(&out).unwrap(), body());
}

#[test]
fn skip_without_checksum_keeps_a_file_of_the_served_size() {
    let base = crate::test_server::serve(vec![("/file".into(), body())]);
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("file");
    let local = vec![7u8; body().len()];
    std::fs::write(&out, &local).unwrap();

    Download::new(format!("{base}/file"))
        .output(out.to_string_lossy())
        .overwrite(OverwriteMode::Skip)
        .execute()
        .unwrap();
    assert_eq!(std::fs::read(&out).unwrap(), local);
}

#[test]
fn resume_past_the_end_of_a_short_file_starts_over() {
    let base = crate::test_server::serve(vec![("/file".into(), body())]);
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("file");
    std::fs::write(&out, &body()[..100]).unwrap();
    let stale = ResumeInfo {
        downloaded: 10_000,
        total: body().len() as u64,
        etag: None,
        last_modified: None,
        segments: None,
    };
    if write_resume(&out, &stale).is_err() {
        eprintln!("skipping: filesystem lacks user xattrs");
        return;
    }

    Download::new(format!("{base}/file"))
        .output(out.to_string_lossy())
        .overwrite(OverwriteMode::Skip)
        .execute()
        .unwrap();
    assert_eq!(std::fs::read(&out).unwrap(), body());
}

#[test]
fn resume_continues_from_the_recorded_offset() {
    let base = crate::test_server::serve(vec![("/file".into(), body())]);
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("file");
    std::fs::write(&out, &body()[..12_000]).unwrap();
    let info = ResumeInfo {
        downloaded: 8_000,
        total: body().len() as u64,
        etag: Some("\"test-etag\"".into()),
        last_modified: None,
        segments: None,
    };
    if write_resume(&out, &info).is_err() {
        eprintln!("skipping: filesystem lacks user xattrs");
        return;
    }

    let resumed = Arc::new(std::sync::Mutex::new(None));
    let seen = resumed.clone();
    Download::new(format!("{base}/file"))
        .output(out.to_string_lossy())
        .overwrite(OverwriteMode::Skip)
        .progress(move |p| {
            if let Progress::Resuming {
                current, ..
            } = p
            {
                *seen.lock().unwrap() = Some(current);
            }
        })
        .execute()
        .unwrap();
    assert_eq!(*resumed.lock().unwrap(), Some(8_000));
    assert_eq!(std::fs::read(&out).unwrap(), body());
}

#[test]
fn stale_segment_validators_restart_without_splicing() {
    let base = crate::test_server::serve(vec![("/file".into(), body())]);
    for (stored, observed) in [
        (Some("W/\"old\""), Some("W/\"old\"")),
        (None, Some("\"new\"")),
        (Some("\"old\""), Some("\"new\"")),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("file");
        std::fs::write(&path, vec![42; body().len()]).unwrap();
        let info = ResumeInfo {
            downloaded: 8000,
            total: body().len() as u64,
            etag: stored.map(String::from),
            last_modified: None,
            segments: Some(vec![SegmentProgress {
                start: 0,
                end: body().len() as u64 - 1,
                written: 8000,
            }]),
        };
        if write_resume(&path, &info).is_err() {
            return;
        }
        let remote = RemoteInfo {
            size: Some(body().len() as u64),
            ranges_ok: true,
            etag: observed.map(String::from),
        };
        Download::new(format!("{base}/file"))
            .connections(1)
            .download_to_file(&path, Some(info), Some(remote))
            .unwrap();
        assert_eq!(std::fs::read(path).unwrap(), body());
    }
}

#[test]
fn single_connection_restarts_segmented_resume_as_one_stream() {
    let (base, requests) =
        crate::test_server::serve_with(vec![("/file".into(), body())], Default::default());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("file");
    std::fs::write(&path, vec![42; body().len()]).unwrap();
    let info = ResumeInfo {
        downloaded: 8000,
        total: body().len() as u64,
        etag: Some("\"test-etag\"".into()),
        last_modified: None,
        segments: Some(vec![SegmentProgress {
            start: 0,
            end: body().len() as u64 - 1,
            written: 8000,
        }]),
    };
    if write_resume(&path, &info).is_err() {
        eprintln!("skipping: filesystem lacks user xattrs");
        return;
    }
    Download::new(format!("{base}/file"))
        .connections(1)
        .download_to_file(&path, Some(info), None)
        .unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), body());
    assert_eq!(
        requests.lock().unwrap().as_slice(),
        ["GET /file range=None"]
    );
    assert!(read_usable_resume(&path).is_none());
}

#[test]
fn invalid_segment_plan_restarts_without_a_head_request() {
    let (base, requests) =
        crate::test_server::serve_with(vec![("/file".into(), body())], Default::default());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("file");
    std::fs::write(&path, vec![42; body().len()]).unwrap();
    let info = ResumeInfo {
        downloaded: 8000,
        total: body().len() as u64,
        etag: Some("\"test-etag\"".into()),
        last_modified: None,
        segments: Some(vec![SegmentProgress {
            start: 1,
            end: body().len() as u64 - 1,
            written: 8000,
        }]),
    };
    Download::new(format!("{base}/file"))
        .connections(1)
        .download_to_file(&path, Some(info), None)
        .unwrap();
    assert_eq!(std::fs::read(path).unwrap(), body());
    let requests = requests.lock().unwrap();
    assert_eq!(requests.as_slice(), ["GET /file range=None"]);
}

#[test]
fn partial_response_rejects_changed_etag() {
    let info = ResumeInfo {
        downloaded: 8,
        total: 20,
        etag: Some("\"old\"".into()),
        last_modified: None,
        segments: None,
    };
    let (base, _) = crate::test_server::serve_with(
        vec![("/file".into(), vec![0; 20])],
        crate::test_server::ServeOptions {
            etag: Some("\"new\"".into()),
            ..Default::default()
        },
    );
    let response = Http::fetch_range(&format!("{base}/file"), 8, 19, None, false).unwrap();
    assert!(matches!(
        check_partial_response(&response, &info),
        Err(DownloadError::ResumeMismatch)
    ));
}

#[test]
fn fresh_download_without_strong_etag_uses_one_stream() {
    let data = vec![7; segmented::MIN_SEGMENTED_TOTAL as usize];
    for etag in [None, Some("W/\"weak\"".to_string())] {
        let (base, requests) = crate::test_server::serve_with(
            vec![("/file".into(), data.clone())],
            crate::test_server::ServeOptions {
                etag,
                ..Default::default()
            },
        );
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("file");
        Download::new(format!("{base}/file"))
            .connections(2)
            .download_to_file(&path, None, None)
            .unwrap();
        assert_eq!(std::fs::read(path).unwrap(), data);
        assert_eq!(
            requests.lock().unwrap().as_slice(),
            ["HEAD /file range=None", "GET /file range=None"]
        );
    }
}

#[test]
fn weak_single_resume_restarts() {
    let base = crate::test_server::serve(vec![("/file".into(), body())]);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("file");
    std::fs::write(&path, vec![42; 8000]).unwrap();
    let info = ResumeInfo {
        downloaded: 8000,
        total: body().len() as u64,
        etag: Some("W/\"old\"".into()),
        last_modified: None,
        segments: None,
    };
    if write_resume(&path, &info).is_err() {
        return;
    }
    Download::new(format!("{base}/file"))
        .connections(1)
        .download_to_file(&path, Some(info), None)
        .unwrap();
    assert_eq!(std::fs::read(path).unwrap(), body());
}

#[test]
fn single_resume_takes_precedence_over_segmenting() {
    let data = vec![7; segmented::MIN_SEGMENTED_TOTAL as usize];
    let (base, requests) =
        crate::test_server::serve_with(vec![("/file".into(), data.clone())], Default::default());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("file");
    std::fs::write(&path, &data[..8000]).unwrap();
    let info = ResumeInfo {
        downloaded: 8000,
        total: data.len() as u64,
        etag: Some("\"test-etag\"".into()),
        last_modified: None,
        segments: None,
    };
    let remote = RemoteInfo {
        size: Some(data.len() as u64),
        ranges_ok: true,
        etag: Some("\"test-etag\"".into()),
    };
    Download::new(format!("{base}/file"))
        .download_to_file(&path, Some(info), Some(remote))
        .unwrap();
    assert_eq!(std::fs::read(path).unwrap(), data);
    assert!(
        requests
            .lock()
            .unwrap()
            .iter()
            .any(|r| r.contains("range=Some((8000, None))"))
    );
}

#[test]
fn failed_segmented_restart_keeps_zeroed_state_for_new_allocation() {
    let data = vec![7; segmented::MIN_SEGMENTED_TOTAL as usize];
    let (base, _) = crate::test_server::serve_with(
        vec![("/file".into(), data.clone())],
        crate::test_server::ServeOptions {
            close_after_bytes: Some(0),
            ..Default::default()
        },
    );
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("file");
    std::fs::write(&path, vec![42; 1000]).unwrap();
    let total = data.len() as u64;
    let ranges = segmented::plan(total, 2);
    let old = ResumeInfo {
        downloaded: 1000,
        total,
        etag: Some("\"test-etag\"".into()),
        last_modified: None,
        segments: Some(
            ranges
                .iter()
                .enumerate()
                .map(|(i, &(start, end))| {
                    SegmentProgress {
                        start,
                        end,
                        written: if i == 0 { 1000 } else { 0 },
                    }
                })
                .collect(),
        ),
    };
    if write_resume(&path, &old).is_err() {
        return;
    }
    let dl = Download::new(format!("{base}/file")).connections(2);
    let written = vec![1000, 0];
    assert!(
        dl.download_segmented(&path, total, ranges, written, Some("\"test-etag\""))
            .is_err()
    );
    assert_eq!(std::fs::metadata(&path).unwrap().len(), total);
    let saved = crate::xattr::read_resume(&path).unwrap();
    assert_eq!(saved.downloaded, 0);
    assert!(saved.segments.unwrap().iter().all(|s| s.written == 0));
}

#[test]
fn failed_segmented_allocation_keeps_zero_marker() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("output");
    std::fs::write(&path, b"old data").unwrap();
    let old = ResumeInfo {
        downloaded: 1,
        total: 8,
        etag: Some("\"old\"".into()),
        last_modified: None,
        segments: Some(vec![SegmentProgress {
            start: 0,
            end: 7,
            written: 1,
        }]),
    };
    if write_resume(&path, &old).is_err() {
        eprintln!("skipping: filesystem lacks user xattrs");
        return;
    }
    let dl = Download::new("http://127.0.0.1/unused").connections(2);
    assert!(
        dl.download_segmented(
            &path,
            u64::MAX,
            vec![(0, u64::MAX - 1)],
            vec![0],
            Some("\"new\"")
        )
        .is_err()
    );
    let saved = crate::xattr::read_resume(&path).unwrap();
    assert_eq!(saved.downloaded, 0);
    assert_eq!(saved.segments.unwrap()[0].written, 0);
    assert_eq!(std::fs::metadata(&path).unwrap().len(), 0);
}

#[test]
fn segmented_initialization_refuses_symlink_without_touching_target() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("target");
    let path = dir.path().join("output");
    std::fs::write(&target, b"keep me").unwrap();
    std::os::unix::fs::symlink(&target, &path).unwrap();
    let dl = Download::new("http://127.0.0.1/unused").connections(2);
    assert!(
        dl.download_segmented(&path, 16, vec![(0, 15)], vec![0], Some("\"tag\""))
            .is_err()
    );
    assert_eq!(std::fs::read(&target).unwrap(), b"keep me");
}

#[test]
fn a_symlink_planted_at_the_output_is_not_followed() {
    let base = crate::test_server::serve(vec![("/file".into(), body())]);
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("target");
    let out = dir.path().join("file");
    std::os::unix::fs::symlink(&target, &out).unwrap();

    let result = Download::new(format!("{base}/file"))
        .output(out.to_string_lossy())
        .overwrite(OverwriteMode::Skip)
        .execute();
    assert!(result.is_err());
    assert!(
        !target.exists(),
        "the download was written through the link"
    );
}

#[test]
fn a_checksum_is_refused_on_stdout() {
    let result = Download::new("http://127.0.0.1:9/file")
        .output("-")
        .checksum("abc")
        .execute();
    assert!(matches!(result, Err(DownloadError::ChecksumOnStdout)));
}

#[test]
fn verify_checksum_rejects_mismatch() {
    let f = temp_with(b"hello soar");
    let dl = Download::new("https://example.com/x").checksum("deadbeef");
    match dl.verify_checksum(f.path()) {
        Err(DownloadError::ChecksumMismatch {
            expected, ..
        }) => {
            assert_eq!(expected, "deadbeef");
        }
        other => panic!("expected ChecksumMismatch, got {other:?}"),
    }
}

#[test]
fn preparing_is_reported_once() {
    let base = crate::test_server::serve(vec![("/file".into(), body())]);
    let dir = tempfile::tempdir().unwrap();
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let record = seen.clone();

    Download::new(format!("{base}/file"))
        .output(dir.path().join("file").to_string_lossy())
        .progress(move |p| record.lock().unwrap().push(p))
        .execute()
        .unwrap();

    let seen = seen.lock().unwrap();
    let preparing = seen
        .iter()
        .filter(|p| matches!(p, Progress::Preparing))
        .count();
    assert_eq!(preparing, 1);
    assert!(matches!(seen[0], Progress::Preparing));
}
