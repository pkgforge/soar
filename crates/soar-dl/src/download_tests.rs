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

#[test]
fn skip_preserves_ordinary_permissions_on_http_replacement() {
    let mode = |path: &Path| path.metadata().unwrap().permissions().mode() & 0o7777;
    for (payload, original, expected) in [
        (b"#!/bin/sh\n".as_slice(), 0o750, 0o750),
        (b"private", 0o600, 0o600),
        (b"no special bits", 0o7700, 0o700),
        (b"\x7fELFpayload", 0o600, 0o755),
    ] {
        let base = crate::test_server::serve(vec![("/file".into(), payload.to_vec())]);
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("file");
        let alias = dir.path().join("alias");
        fs::write(&out, b"old").unwrap();
        fs::hard_link(&out, &alias).unwrap();
        fs::set_permissions(&out, Permissions::from_mode(original)).unwrap();

        Download::new(format!("{base}/file"))
            .output(out.to_string_lossy())
            .overwrite(OverwriteMode::Skip)
            .execute()
            .unwrap();

        assert_eq!(fs::read(&out).unwrap(), payload);
        assert_eq!(mode(&out), expected);
        assert_eq!(fs::read(&alias).unwrap(), b"old");
        assert_eq!(mode(&alias), original);
    }
}

#[test]
fn skip_keeps_existing_output_on_interrupted_replacement() {
    for refuse_head in [true, false] {
        let (base, requests) = crate::test_server::serve_with(
            vec![("/file".into(), body())],
            crate::test_server::ServeOptions {
                refuse_head,
                close_after_bytes: Some(100),
                ..Default::default()
            },
        );
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("file");
        fs::write(&out, b"keep this file").unwrap();

        let result = Download::new(format!("{base}/file"))
            .output(out.to_string_lossy())
            .connections(1)
            .overwrite(OverwriteMode::Skip)
            .execute();

        assert!(result.is_err());
        let requests = requests.lock().unwrap();
        assert!(requests.iter().any(|r| r.starts_with("HEAD ")));
        assert!(requests.iter().any(|r| r.starts_with("GET ")));
        assert_eq!(fs::read(&out).unwrap(), b"keep this file");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}

#[test]
fn force_restarts_without_destroying_a_checkpoint_on_failure() {
    let (base, requests) = crate::test_server::serve_with(
        vec![("/file".into(), body())],
        crate::test_server::ServeOptions {
            close_first_get_after: Some(100),
            ..Default::default()
        },
    );
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("file");
    fs::write(&out, b"old").unwrap();
    let info = ResumeInfo {
        downloaded: 3,
        total: body().len() as u64,
        etag: Some("\"test-etag\"".into()),
        last_modified: None,
        segments: None,
    };
    if write_resume(&out, &info).is_err() {
        eprintln!("skipping: filesystem lacks user xattrs");
        return;
    }
    let dl = Download::new(format!("{base}/file"))
        .output(out.to_string_lossy())
        .connections(1)
        .overwrite(OverwriteMode::Force);

    assert!(dl.clone().execute().is_err());
    assert_eq!(fs::read(&out).unwrap(), b"old");
    assert_eq!(read_usable_resume(&out).unwrap().downloaded, 3);
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    dl.execute().unwrap();
    assert_eq!(fs::read(&out).unwrap(), body());
    assert!(read_usable_resume(&out).is_none());
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert!(requests.iter().all(|r| r.ends_with("range=None")));
}

#[test]
fn skip_keeps_existing_output_on_bad_replacement_checksum() {
    check_bad_replacement_checksum(OverwriteMode::Skip);
}

#[test]
fn force_keeps_existing_output_on_bad_replacement_checksum() {
    check_bad_replacement_checksum(OverwriteMode::Force);
}

fn check_bad_replacement_checksum(mode: OverwriteMode) {
    let base = crate::test_server::serve(vec![("/file".into(), body())]);
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("file");
    fs::write(&out, b"keep this file").unwrap();

    let result = Download::new(format!("{base}/file"))
        .output(out.to_string_lossy())
        .overwrite(mode)
        .checksum("bad checksum")
        .execute();

    assert!(matches!(
        result,
        Err(DownloadError::ChecksumMismatch { .. })
    ));
    assert_eq!(fs::read(&out).unwrap(), b"keep this file");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn skip_does_not_publish_over_a_file_changed_during_replacement() {
    let base = crate::test_server::serve(vec![("/file".into(), body())]);
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("file");
    fs::write(&out, b"original").unwrap();
    let changed = out.clone();
    let other = dir.path().join("other");
    fs::write(&other, b"other writer").unwrap();

    let result = Download::new(format!("{base}/file"))
        .output(out.to_string_lossy())
        .overwrite(OverwriteMode::Skip)
        .progress(move |p| {
            if matches!(p, Progress::Complete { .. }) {
                fs::rename(&other, &changed).unwrap();
            }
        })
        .execute();

    assert!(result.is_err());
    assert_eq!(fs::read(&out).unwrap(), b"other writer");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

fn compressed_payload() -> Vec<u8> {
    let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    gzip.write_all(b"expanded").unwrap();
    gzip.finish().unwrap()
}

#[test]
fn skip_rechecks_the_destination_before_extracting_a_replacement() {
    let base = crate::test_server::serve(vec![("/file".into(), compressed_payload())]);
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("tool.gz");
    fs::write(&out, b"original").unwrap();
    let alias = dir.path().join("alias");
    fs::hard_link(&out, &alias).unwrap();
    let changed = out.clone();
    let other = dir.path().join("other");
    fs::write(&other, b"other writer").unwrap();

    let result = Download::new(format!("{base}/file"))
        .output(out.to_string_lossy())
        .overwrite(OverwriteMode::Skip)
        .extract(true)
        .progress(move |p| {
            if matches!(p, Progress::Complete { .. }) {
                fs::rename(&other, &changed).unwrap();
            }
        })
        .execute();

    assert!(result.is_err());
    assert_eq!(fs::read(out).unwrap(), b"other writer");
    assert_eq!(fs::read(alias).unwrap(), b"original");
    assert!(!dir.path().join("tool").exists());
}

#[test]
fn skip_extracts_replacements_by_original_name_without_overwriting_the_archive() {
    let bytes = compressed_payload();
    let base = crate::test_server::serve(vec![("/file".into(), bytes.clone())]);
    for name in ["tool.gz", "tool"] {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join(name);
        fs::write(&out, b"original").unwrap();
        let result = Download::new(format!("{base}/file"))
            .output(out.to_string_lossy())
            .overwrite(OverwriteMode::Skip)
            .extract(true)
            .execute();
        if name == "tool.gz" {
            assert_eq!(result.unwrap(), out);
            assert_eq!(fs::read(&out).unwrap(), bytes);
            assert_eq!(fs::read(dir.path().join("tool")).unwrap(), b"expanded");
        } else {
            assert!(result.is_err());
            assert_eq!(fs::read(&out).unwrap(), b"original");
        }
    }
}

fn force_extract(dir: &Path, name: &str) -> Result<PathBuf, DownloadError> {
    let base = crate::test_server::serve(vec![("/file".into(), compressed_payload())]);
    Download::new(format!("{base}/file"))
        .output(dir.join(name).to_string_lossy())
        .overwrite(OverwriteMode::Force)
        .extract(true)
        .execute()
}

#[test]
fn force_extracts_over_members_from_an_earlier_run() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("tool.gz"), b"original").unwrap();
    fs::write(dir.path().join("tool"), b"earlier").unwrap();

    force_extract(dir.path(), "tool.gz").unwrap();

    assert_eq!(
        fs::read(dir.path().join("tool.gz")).unwrap(),
        compressed_payload()
    );
    assert_eq!(fs::read(dir.path().join("tool")).unwrap(), b"expanded");
}

#[test]
fn force_replaces_a_member_symlink_without_writing_through_it() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("tool.gz"), b"original").unwrap();
    fs::write(dir.path().join("target"), b"keep").unwrap();
    std::os::unix::fs::symlink("target", dir.path().join("tool")).unwrap();

    force_extract(dir.path(), "tool.gz").unwrap();

    assert!(!dir.path().join("tool").is_symlink());
    assert_eq!(fs::read(dir.path().join("tool")).unwrap(), b"expanded");
    assert_eq!(fs::read(dir.path().join("target")).unwrap(), b"keep");
}

#[test]
fn force_never_extracts_over_its_own_archive() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("tool"), b"original").unwrap();

    assert!(force_extract(dir.path(), "tool").is_err());

    assert_eq!(fs::read(dir.path().join("tool")).unwrap(), b"original");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn force_keeps_a_directory_where_a_member_file_would_go() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("tool.gz"), b"original").unwrap();
    fs::create_dir(dir.path().join("tool")).unwrap();

    assert!(force_extract(dir.path(), "tool.gz").is_err());

    assert_eq!(fs::read(dir.path().join("tool.gz")).unwrap(), b"original");
    assert!(dir.path().join("tool").is_dir());
}

#[test]
fn a_managed_retry_can_resume_after_two_interruptions() {
    let payload = vec![7; 2 * 1024 * 1024];
    let (base, requests) = crate::test_server::serve_with(
        vec![("/file".into(), payload.clone())],
        crate::test_server::ServeOptions {
            close_first_get_after: Some(100 * 1024),
            close_after_bytes: Some(1280 * 1024),
            require_if_range: true,
            ..Default::default()
        },
    );
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("file");
    let install = || {
        Download::new(format!("{base}/file"))
            .output(path.to_string_lossy())
            .connections(1)
            .execute_for_install(&dir.path().join("scratch"))
    };

    assert!(install().unwrap_err().is_transient());
    assert_eq!(path.metadata().unwrap().len(), 100 * 1024);
    assert!(read_usable_resume(&path).is_none());
    assert!(install().unwrap_err().is_transient());
    assert_eq!(path.metadata().unwrap().len(), 1280 * 1024);
    if matches!(resume_bytes(&File::open(&path).unwrap()), Err(e) if e.kind() == std::io::ErrorKind::Unsupported)
    {
        eprintln!("skipping ranged retry: filesystem lacks user xattrs");
        return;
    }
    let checkpoint = read_usable_resume(&path).unwrap();
    assert!(checkpoint.downloaded >= 1024 * 1024);
    assert_eq!(checkpoint.etag.as_deref(), Some("\"test-etag\""));

    assert_eq!(install().unwrap(), path);
    assert_eq!(fs::read(&path).unwrap(), payload);
    assert!(read_usable_resume(&path).is_none());
    // The last GET can fit within the server's cap only if it resumes.
    assert_eq!(
        requests.lock().unwrap().last().unwrap(),
        &format!("GET /file range=Some(({}, None))", checkpoint.downloaded)
    );
    assert_eq!(install().unwrap(), path);
    assert_eq!(
        requests.lock().unwrap().last().unwrap(),
        "HEAD /file range=None"
    );
}

#[test]
fn managed_install_requires_an_explicit_output_file() {
    let dir = tempfile::tempdir().unwrap();
    let (base, requests) = crate::test_server::serve_with(vec![], Default::default());
    for output in [None, Some(""), Some("-"), dir.path().to_str()] {
        let mut dl = Download::new(format!("{base}/file"));
        if let Some(name) = output {
            dl = dl.output(name);
        }
        assert!(matches!(
            dl.execute_for_install(&dir.path().join("scratch")),
            Err(DownloadError::Io(e)) if e.kind() == std::io::ErrorKind::InvalidInput
        ));
    }
    assert!(requests.lock().unwrap().is_empty());
}

#[test]
fn a_bare_output_name_extracts_into_the_current_directory() {
    assert_eq!(output_directory(Path::new("pkg.tar.gz")), Path::new("."));
    assert_eq!(output_directory(Path::new("./pkg.tar.gz")), Path::new("."));
    assert_eq!(
        output_directory(Path::new("dir/pkg.tar.gz")),
        Path::new("dir")
    );
    assert_eq!(output_directory(Path::new("/pkg.tar.gz")), Path::new("/"));
}
