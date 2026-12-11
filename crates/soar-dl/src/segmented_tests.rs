use std::sync::Mutex;

use super::*;
use crate::{
    download::Download,
    test_server::{self, ServeOptions},
    types::OverwriteMode,
};

fn supports_xattrs() -> bool {
    let file = tempfile::NamedTempFile::new().unwrap();
    match xattr::set(file.path(), "user.soar.test", b"test") {
        Ok(()) => true,
        Err(err) if err.kind() == std::io::ErrorKind::Unsupported => false,
        Err(err) => panic!("failed to test xattr support: {err}"),
    }
}

fn body(mib: usize) -> Vec<u8> {
    ((0..mib * 1024 * 1024).map(|i| (i % 251) as u8)).collect()
}

fn ranges_are_contiguous(ranges: &[(u64, u64)], total: u64) -> bool {
    let mut next = 0;
    for &(start, end) in ranges {
        if start != next || end < start {
            return false;
        }
        next = end + 1;
    }
    next == total
}

#[test]
fn unsatisfiable_range_triggers_fallback() {
    let base = test_server::serve(vec![("/file".into(), b"small".to_vec())]);
    let file = tempfile::NamedTempFile::new().unwrap();
    let url = format!("{base}/file");
    let result = run(Job {
        url: &url,
        ghcr_blob: false,
        etag: None,
        path: file.path(),
        file: file.as_file(),
        total: 20,
        connections: 1,
        ranges: vec![(10, 19)],
        written: vec![0],
        on_progress: None,
    });
    assert!(matches!(
        result,
        Err(DownloadError::RangeUnsupported { .. })
    ));
}

#[test]
fn retries_without_progress_are_bounded() {
    let (base, requests) = test_server::serve_with(
        vec![("/file".into(), b"hello".to_vec())],
        ServeOptions {
            close_after_bytes: Some(0),
            ..Default::default()
        },
    );
    let file = tempfile::NamedTempFile::new().unwrap();
    let url = format!("{base}/file");
    let result = run(Job {
        url: &url,
        ghcr_blob: false,
        etag: None,
        path: file.path(),
        file: file.as_file(),
        total: 5,
        connections: 1,
        ranges: vec![(0, 4)],
        written: vec![0],
        on_progress: None,
    });
    assert!(result.is_err());
    assert_eq!(requests.lock().unwrap().len(), MAX_ATTEMPTS as usize);
}

#[test]
fn retries_with_tiny_progress_are_bounded() {
    let (base, requests) = test_server::serve_with(
        vec![("/file".into(), vec![42; 100])],
        ServeOptions {
            close_after_bytes: Some(1),
            ..Default::default()
        },
    );
    let file = tempfile::NamedTempFile::new().unwrap();
    let url = format!("{base}/file");
    let result = run(Job {
        url: &url,
        ghcr_blob: false,
        etag: None,
        path: file.path(),
        file: file.as_file(),
        total: 100,
        connections: 1,
        ranges: vec![(0, 99)],
        written: vec![0],
        on_progress: None,
    });
    assert!(result.is_err());
    assert_eq!(requests.lock().unwrap().len(), MAX_CHUNK_FAILURES as usize);
    assert_eq!(
        std::fs::read(file.path()).unwrap().len(),
        MAX_CHUNK_FAILURES as usize
    );
}

#[test]
fn contradictory_etag_is_rejected_before_writing() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0; 4096];
        let _ = stream.read(&mut request);
        let _ = stream.write_all(b"HTTP/1.1 206 Partial Content\r\nETag: \"different\"\r\nContent-Range: bytes 0-4/5\r\nContent-Length: 5\r\nConnection: close\r\n\r\nabcde");
    });
    let file = tempfile::NamedTempFile::new().unwrap();
    let result = run(Job {
        url: &url,
        ghcr_blob: false,
        etag: Some("\"pinned\""),
        path: file.path(),
        file: file.as_file(),
        total: 5,
        connections: 1,
        ranges: vec![(0, 4)],
        written: vec![0],
        on_progress: None,
    });
    assert!(matches!(
        result,
        Err(DownloadError::RangeUnsupported { .. })
    ));
    assert_eq!(file.as_file().metadata().unwrap().len(), 0);
}

#[test]
fn failed_data_sync_does_not_advance_checkpoint() {
    if !supports_xattrs() {
        return;
    }
    let path = tempfile::NamedTempFile::new().unwrap();
    let unsyncable = File::open("/dev/null").unwrap();
    assert!(unsyncable.sync_data().is_err());
    let shared = Arc::new(Shared {
        cancel: AtomicBool::new(false),
        retry_deadline: Mutex::new(None),
        aggregate: AtomicU64::new(REPORT_INTERVAL),
        reported: Mutex::new(0),
        chunk_written: vec![AtomicU64::new(REPORT_INTERVAL)].into_boxed_slice(),
        ranges: Arc::new(vec![(0, REPORT_INTERVAL * 2 - 1)]),
        cursor: AtomicUsize::new(0),
        partial: Mutex::new(Vec::new()),
        claimed: Mutex::new(vec![true]),
    });
    let worker = Worker {
        shared,
        url: "",
        ghcr_blob: false,
        etag: None,
        path: path.path(),
        total: REPORT_INTERVAL * 2,
        file: &unsyncable,
        progress: None,
    };
    worker.maybe_report(REPORT_INTERVAL);
    assert!(crate::xattr::read_resume(path.path()).is_none());
}

#[test]
fn reporting_does_not_block_other_workers() {
    let shared = Arc::new(Shared {
        cancel: AtomicBool::new(false),
        retry_deadline: Mutex::new(None),
        aggregate: AtomicU64::new(REPORT_INTERVAL),
        reported: Mutex::new(0),
        chunk_written: Box::new([]),
        ranges: Arc::new(Vec::new()),
        cursor: AtomicUsize::new(0),
        partial: Mutex::new(Vec::new()),
        claimed: Mutex::new(Vec::new()),
    });
    let guard = shared.reported.lock().unwrap();
    let other = shared.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    let thread = std::thread::spawn(move || {
        let file = tempfile::NamedTempFile::new().unwrap();
        let worker = Worker {
            shared: other,
            url: "",
            ghcr_blob: false,
            etag: None,
            path: file.path(),
            total: REPORT_INTERVAL * 2,
            file: file.as_file(),
            progress: None,
        };
        worker.maybe_report(REPORT_INTERVAL);
        tx.send(()).unwrap();
    });
    let result = rx.recv_timeout(Duration::from_secs(1));
    drop(guard);
    thread.join().unwrap();
    assert!(result.is_ok(), "reporter blocked on checkpoint lock");
}

#[test]
fn retry_wait_observes_cancellation() {
    let shared = Arc::new(Shared {
        cancel: AtomicBool::new(false),
        retry_deadline: Mutex::new(None),
        aggregate: AtomicU64::new(0),
        reported: Mutex::new(0),
        chunk_written: Box::new([]),
        ranges: Arc::new(Vec::new()),
        cursor: AtomicUsize::new(0),
        partial: Mutex::new(Vec::new()),
        claimed: Mutex::new(Vec::new()),
    });
    let other = shared.clone();
    let file = tempfile::NamedTempFile::new().unwrap();
    let worker = Worker {
        shared,
        url: "",
        ghcr_blob: false,
        etag: None,
        path: file.path(),
        total: 0,
        file: file.as_file(),
        progress: None,
    };
    let thread = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(50));
        other.cancel.store(true, Ordering::Relaxed);
    });
    let started = Instant::now();
    assert!(!worker.wait_for_retry(Duration::from_secs(2)));
    assert!(started.elapsed() < Duration::from_secs(1));
    thread.join().unwrap();
}

#[test]
fn rate_limit_retries_are_delayed() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let mut times = Vec::new();
        for _ in 0..MAX_ATTEMPTS {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 4096];
            let _ = stream.read(&mut request);
            times.push(Instant::now());
            stream.write_all(b"HTTP/1.1 429 Too Many Requests\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        }
        times
    });
    let file = tempfile::NamedTempFile::new().unwrap();
    let result = run(Job {
        url: &url,
        ghcr_blob: false,
        etag: None,
        path: file.path(),
        file: file.as_file(),
        total: 5,
        connections: 1,
        ranges: vec![(0, 4)],
        written: vec![0],
        on_progress: None,
    });
    assert!(matches!(
        result,
        Err(DownloadError::HttpError {
            status: 429,
            ..
        })
    ));
    let times = server.join().unwrap();
    assert!(times[1].duration_since(times[0]) >= Duration::from_millis(90));
    assert!(times[2].duration_since(times[1]) >= Duration::from_millis(190));
}

#[test]
fn retry_after_parses_seconds_and_dates() {
    let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    assert_eq!(retry_after(" 12 ", now), Some(Duration::from_secs(12)));
    let future = httpdate::fmt_http_date(now + Duration::from_secs(42));
    assert_eq!(retry_after(&future, now), Some(Duration::from_secs(42)));
    let past = httpdate::fmt_http_date(now - Duration::from_secs(1));
    assert_eq!(retry_after(&past, now), Some(Duration::ZERO));
    assert_eq!(retry_after("invalid", now), None);
    assert!(retry_after("9999999999999999999999999999", now).unwrap() > MAX_RETRY_AFTER);
}

#[test]
fn server_retry_after_delays_next_range_request() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let mut times = Vec::new();
        for response in [
            "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-4/5\r\nContent-Length: 5\r\nConnection: close\r\n\r\nhello",
        ] {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 4096];
            let _ = stream.read(&mut request);
            times.push(Instant::now());
            stream.write_all(response.as_bytes()).unwrap();
        }
        times
    });
    let file = tempfile::NamedTempFile::new().unwrap();
    run(Job {
        url: &url,
        ghcr_blob: false,
        etag: None,
        path: file.path(),
        file: file.as_file(),
        total: 5,
        connections: 1,
        ranges: vec![(0, 4)],
        written: vec![0],
        on_progress: None,
    })
    .unwrap();
    let times = server.join().unwrap();
    assert!(times[1].duration_since(times[0]) >= Duration::from_secs(1));
    assert_eq!(std::fs::read(file.path()).unwrap(), b"hello");
}

#[test]
fn excessive_server_hint_returns_error_without_retry() {
    use std::io::{Read, Write};
    for status in [429, 503] {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 4096];
            let _ = stream.read(&mut request);
            write!(stream, "HTTP/1.1 {status} Error\r\nRetry-After: 61\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            listener.set_nonblocking(true).unwrap();
            std::thread::sleep(Duration::from_millis(400));
            assert!(
                matches!(listener.accept(), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock)
            );
        });
        let file = tempfile::NamedTempFile::new().unwrap();
        let err = run(Job {
            url: &url,
            ghcr_blob: false,
            etag: None,
            path: file.path(),
            file: file.as_file(),
            total: 5,
            connections: 1,
            ranges: vec![(0, 4)],
            written: vec![0],
            on_progress: None,
        })
        .unwrap_err();
        assert!(
            matches!(err, DownloadError::RetryAfter { status: actual, delay, .. } if actual == status && delay == Duration::from_secs(61))
        );
        assert!(!err.is_transient());
        server.join().unwrap();
    }
}

#[test]
fn cancellation_preserves_another_workers_cooldown() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let (mut first, _) = listener.accept().unwrap();
        let (mut second, _) = listener.accept().unwrap();
        let mut request = [0; 4096];
        let _ = first.read(&mut request);
        let _ = second.read(&mut request);
        first.write_all(b"HTTP/1.1 429 Error\r\nRetry-After: 10\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        std::thread::sleep(Duration::from_millis(200));
        second
            .write_all(b"HTTP/1.1 416 Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
            .unwrap();
    });
    let file = tempfile::NamedTempFile::new().unwrap();
    let started = Instant::now();
    let err = run(Job {
        url: &url,
        ghcr_blob: false,
        etag: None,
        path: file.path(),
        file: file.as_file(),
        total: 10,
        connections: 2,
        ranges: vec![(0, 4), (5, 9)],
        written: vec![0, 0],
        on_progress: None,
    })
    .unwrap_err();
    assert!(matches!(
        err,
        DownloadError::RetryAfter {
            status: 429,
            ..
        }
    ));
    assert!(!err.is_transient());
    assert!(started.elapsed() < Duration::from_secs(3));
    server.join().unwrap();
}

#[test]
fn final_attempt_preserves_outstanding_cooldown() {
    use std::io::{Read, Write};
    for delay in [30, 61] {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            for attempt in 0..MAX_ATTEMPTS {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0; 4096];
                let _ = stream.read(&mut request);
                if attempt + 1 == MAX_ATTEMPTS {
                    write!(stream, "HTTP/1.1 429 Error\r\nRetry-After: {delay}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                } else {
                    stream
                        .write_all(
                            b"HTTP/1.1 429 Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        )
                        .unwrap();
                }
            }
        });
        let file = tempfile::NamedTempFile::new().unwrap();
        let err = run(Job {
            url: &url,
            ghcr_blob: false,
            etag: None,
            path: file.path(),
            file: file.as_file(),
            total: 5,
            connections: 1,
            ranges: vec![(0, 4)],
            written: vec![0],
            on_progress: None,
        })
        .unwrap_err();
        assert!(
            matches!(err, DownloadError::RetryAfter { status: 429, delay: d, .. } if d == Duration::from_secs(delay))
        );
        assert!(!err.is_transient());
        server.join().unwrap();
    }
}

#[test]
fn missing_response_remains_a_request_error() {
    use std::io::Read;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        // Accept all retries and close without an HTTP response.
        for _ in 0..MAX_ATTEMPTS {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0; 4096];
            let _ = stream.read(&mut request);
        }
    });
    let file = tempfile::NamedTempFile::new().unwrap();
    let result = run(Job {
        url: &url,
        ghcr_blob: false,
        etag: None,
        path: file.path(),
        file: file.as_file(),
        total: 5,
        connections: 1,
        ranges: vec![(0, 4)],
        written: vec![0],
        on_progress: None,
    });
    assert!(result.is_err());
    server.join().unwrap();
}

#[test]
fn incorrect_content_range_end_triggers_fallback() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0; 4096];
        let _ = stream.read(&mut request);
        let _ = stream.write_all(b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-3/5\r\nContent-Length: 5\r\nConnection: close\r\n\r\nabcde");
    });
    let file = tempfile::NamedTempFile::new().unwrap();
    let result = run(Job {
        url: &url,
        ghcr_blob: false,
        etag: None,
        path: file.path(),
        file: file.as_file(),
        total: 5,
        connections: 1,
        ranges: vec![(0, 4)],
        written: vec![0],
        on_progress: None,
    });
    assert!(matches!(
        result,
        Err(DownloadError::RangeUnsupported { .. })
    ));
}

#[test]
fn plan_queues_chunks_per_connection() {
    assert_eq!(plan(1024 * 1024 * 1024, 8).len(), 32);
    assert_eq!(plan(4 * 1024 * 1024 * 1024, 32).len(), 128);
    assert_eq!(plan(2 * 1024 * 1024 * 1024, 1).len(), 4);
}

#[test]
fn plan_splits_evenly_and_covers_the_file() {
    let total = 100 * 1024 * 1024;
    let ranges = plan(total, 8);
    assert_eq!(ranges.len(), 25);
    assert!(ranges_are_contiguous(&ranges, total));
}

#[test]
fn plan_respects_the_segment_minimum() {
    let total = 8 * 1024 * 1024;
    let ranges = plan(total, 8);
    assert_eq!(ranges.len(), 2);
    assert!(ranges_are_contiguous(&ranges, total));
}

#[test]
fn plan_of_an_empty_file_has_no_segments() {
    assert!(plan(0, 8).is_empty());
}

#[test]
fn plan_of_a_tiny_file_is_one_segment() {
    let ranges = plan(1024, 8);
    assert_eq!(ranges, vec![(0, 1023)]);
}

#[test]
fn resume_state_that_cannot_describe_the_resource_is_refused() {
    let seg = |start, end, written| {
        SegmentProgress {
            start,
            end,
            written,
        }
    };
    let total = 100;

    assert!(plan_from_resume(total, &[]).is_none());
    assert!(plan_from_resume(total, &[seg(0, 100, 50)]).is_none());
    assert!(plan_from_resume(total, &[seg(0, 99, 101)]).is_none());
    assert!(plan_from_resume(total, &[seg(60, 10, 5)]).is_none());

    let resumed = plan_from_resume(total, &[seg(0, 49, 10), seg(50, 99, 50)]).unwrap();
    assert_eq!(resumed.ranges, vec![(0, 49), (50, 99)]);
    assert_eq!(resumed.written, vec![10, 50]);
    assert_eq!(resumed.current, 60);
}

#[test]
fn a_large_download_is_fetched_in_segments() {
    if !supports_xattrs() {
        return;
    }
    let content = body(16);
    let base = test_server::serve(vec![("/file".into(), content.clone())]);
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("file");

    Download::new(format!("{base}/file"))
        .output(out.to_string_lossy())
        .overwrite(OverwriteMode::Force)
        .execute()
        .unwrap();

    assert_eq!(std::fs::read(&out).unwrap(), content);
    assert!(read_resume_segments(&out).is_none(), "resume state kept");
}

#[test]
fn a_multi_chunk_download_reassembles() {
    if !supports_xattrs() {
        return;
    }
    let content = body(96);
    let (base, requests) = test_server::serve_with(
        vec![("/file".into(), content.clone())],
        ServeOptions::default(),
    );
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("file");

    let seen = Arc::new(Mutex::new(Vec::new()));
    let record = seen.clone();
    Download::new(format!("{base}/file"))
        .output(out.to_string_lossy())
        .overwrite(OverwriteMode::Force)
        .connections(8)
        .progress(move |p| record.lock().unwrap().push(p))
        .execute()
        .unwrap();

    let seen = seen.lock().unwrap();
    let chunks: Vec<_> = seen
        .iter()
        .filter_map(|p| {
            match p {
                Progress::Chunk {
                    current, ..
                } => Some(*current),
                _ => None,
            }
        })
        .collect();
    assert!(chunks.windows(2).all(|w| w[0] < w[1]), "{chunks:?}");
    assert_eq!(chunks.last(), Some(&(content.len() as u64)));
    assert_eq!(std::fs::read(&out).unwrap(), content);
    let requests = requests.lock().unwrap();
    let gets = requests.iter().filter(|r| r.starts_with("GET")).count();
    assert_eq!(gets, 24, "96 MiB over 24 queued chunks: {requests:?}");
}

#[test]
fn a_compressing_server_still_yields_the_stored_bytes() {
    if !supports_xattrs() {
        return;
    }
    // Incompressible, so the coded body is large enough to be split too.
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let content: Vec<u8> = (0..8 * 1024 * 1024)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state as u8
        })
        .collect();
    let (base, requests) = test_server::serve_with(
        vec![("/file".into(), content.clone())],
        ServeOptions {
            gzip_when_accepted: true,
            ..Default::default()
        },
    );
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("file");

    Download::new(format!("{base}/file"))
        .output(out.to_string_lossy())
        .overwrite(OverwriteMode::Force)
        .connections(2)
        .execute()
        .unwrap();

    assert_eq!(std::fs::read(&out).unwrap(), content);
    let requests = requests.lock().unwrap();
    assert!(
        requests
            .iter()
            .any(|r| r.starts_with("GET") && r.contains("Some((4194304")),
        "{requests:?}"
    );
}

#[test]
fn workers_issue_overlapping_range_requests() {
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
    };

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(3);
        let mut pending = Vec::new();
        while pending.len() < 2 && Instant::now() < deadline {
            match listener.accept() {
                Ok((stream, _)) => {
                    stream
                        .set_read_timeout(Some(Duration::from_secs(2)))
                        .unwrap();
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut range = String::new();
                    loop {
                        let mut line = String::new();
                        if reader.read_line(&mut line).unwrap() == 0 || line.trim().is_empty() {
                            break;
                        }
                        if line.to_ascii_lowercase().starts_with("range:") {
                            range = line;
                        }
                    }
                    pending.push((stream, range));
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(err) => panic!("accept failed: {err}"),
            }
        }
        let overlapping = pending.len();
        for (mut stream, range) in pending {
            let (span, content) = if range.contains("bytes=0-4") {
                ("0-4", "abcde")
            } else {
                assert!(range.contains("bytes=5-9"), "unexpected range: {range}");
                ("5-9", "fghij")
            };
            write!(stream, "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {span}/10\r\nContent-Length: 5\r\nConnection: close\r\n\r\n{content}").unwrap();
        }
        overlapping
    });
    let file = tempfile::NamedTempFile::new().unwrap();
    let result = run(Job {
        url: &url,
        ghcr_blob: false,
        etag: None,
        path: file.path(),
        file: file.as_file(),
        total: 10,
        connections: 2,
        ranges: vec![(0, 4), (5, 9)],
        written: vec![0, 0],
        on_progress: None,
    });
    assert_eq!(server.join().unwrap(), 2, "requests did not overlap");
    result.unwrap();
    assert_eq!(std::fs::read(file.path()).unwrap(), b"abcdefghij");
}

#[test]
fn the_planned_number_of_connections_is_used() {
    if !supports_xattrs() {
        return;
    }
    let content = body(16);
    let (base, requests) = test_server::serve_with(
        vec![("/file".into(), content.clone())],
        ServeOptions::default(),
    );
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("file");

    Download::new(format!("{base}/file"))
        .output(out.to_string_lossy())
        .overwrite(OverwriteMode::Force)
        .connections(8)
        .execute()
        .unwrap();

    assert_eq!(std::fs::read(&out).unwrap(), content);
    let requests = requests.lock().unwrap();
    let gets: Vec<_> = requests.iter().filter(|r| r.starts_with("GET")).collect();
    assert_eq!(gets.len(), 4, "16 MiB over 4 MiB chunks: {requests:?}");
    let ranged = gets.iter().filter(|r| r.contains("Some")).count();
    assert_eq!(ranged, 4, "every chunk on its own range: {requests:?}");
}

#[test]
fn a_server_without_ranges_downloads_in_one_stream() {
    let content = body(16);
    let (base, requests) = test_server::serve_with(
        vec![("/file".into(), content.clone())],
        ServeOptions {
            ignore_ranges: true,
            ..Default::default()
        },
    );
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("file");

    Download::new(format!("{base}/file"))
        .output(out.to_string_lossy())
        .overwrite(OverwriteMode::Force)
        .execute()
        .unwrap();

    assert_eq!(std::fs::read(&out).unwrap(), content);
    let requests = requests.lock().unwrap();
    let probed = |r: &String| r.contains("range=Some((0, Some(0)))");
    assert!(
        requests
            .iter()
            .filter(|r| r.starts_with("GET"))
            .all(|r| probed(r) || r.ends_with("range=None")),
        "only the one-byte probe asked for a range: {requests:?}"
    );
}

#[test]
fn a_server_that_lies_about_ranges_falls_back_to_one_stream() {
    let content = body(16);
    let (base, requests) = test_server::serve_with(
        vec![("/file".into(), content.clone())],
        ServeOptions {
            lie_about_ranges: true,
            ..Default::default()
        },
    );
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("file");

    Download::new(format!("{base}/file"))
        .output(out.to_string_lossy())
        .overwrite(OverwriteMode::Force)
        .execute()
        .unwrap();

    assert_eq!(std::fs::read(&out).unwrap(), content);
    let requests = requests.lock().unwrap();
    assert!(
        requests
            .iter()
            .any(|r| r.starts_with("GET") && r.ends_with("range=None")),
        "the fallback fetched without a range: {requests:?}"
    );
}

#[test]
fn a_server_that_refuses_head_still_downloads_in_segments() {
    if !supports_xattrs() {
        return;
    }
    let content = body(16);
    let (base, requests) = test_server::serve_with(
        vec![("/file".into(), content.clone())],
        ServeOptions {
            refuse_head: true,
            ..Default::default()
        },
    );
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("file");

    Download::new(format!("{base}/file"))
        .output(out.to_string_lossy())
        .overwrite(OverwriteMode::Force)
        .execute()
        .unwrap();

    assert_eq!(std::fs::read(&out).unwrap(), content);
    let requests = requests.lock().unwrap();
    let gets: Vec<_> = requests.iter().filter(|r| r.starts_with("GET")).collect();
    assert_eq!(gets.len(), 5, "the probe plus 4 chunks: {requests:?}");
}

#[test]
fn a_server_that_refuses_head_and_ranges_downloads_in_one_stream() {
    let content = body(16);
    let (base, requests) = test_server::serve_with(
        vec![("/file".into(), content.clone())],
        ServeOptions {
            refuse_head: true,
            ignore_ranges: true,
            ..Default::default()
        },
    );
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("file");

    Download::new(format!("{base}/file"))
        .output(out.to_string_lossy())
        .overwrite(OverwriteMode::Force)
        .execute()
        .unwrap();

    assert_eq!(std::fs::read(&out).unwrap(), content);
    let requests = requests.lock().unwrap();
    let probed = |r: &String| r.contains("range=Some((0, Some(0)))");
    assert!(
        requests
            .iter()
            .filter(|r| r.starts_with("GET"))
            .all(|r| probed(r) || r.ends_with("range=None")),
        "only the one-byte probe asked for a range: {requests:?}"
    );
}

#[test]
fn repeated_interruptions_with_progress_complete() {
    if !supports_xattrs() {
        return;
    }
    let content = body(16);
    let interrupted = test_server::serve_with(
        vec![("/file".into(), content.clone())],
        ServeOptions {
            close_after_bytes: Some(1024 * 1024),
            ..Default::default()
        },
    )
    .0;
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("file");
    let target = format!("{interrupted}/file");

    let first = Download::new(&target)
        .output(out.to_string_lossy())
        .overwrite(OverwriteMode::Skip)
        .execute();
    first.unwrap();
    assert_eq!(std::fs::read(&out).unwrap(), content);
}

#[test]
fn a_mixed_state_resume_fetches_only_what_is_missing() {
    if !supports_xattrs() {
        return;
    }
    let content = body(32);
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("file");

    // Plant a half-finished 8-chunk download: two chunks complete, three
    // half written, three untouched.
    let ranges = plan(content.len() as u64, 8);
    assert_eq!(ranges.len(), 8);
    let file = std::fs::File::create(&out).unwrap();
    file.set_len(content.len() as u64).unwrap();
    let segments: Vec<SegmentProgress> = ranges
        .iter()
        .enumerate()
        .map(|(i, &(start, end))| {
            let len = end - start + 1;
            let written = match i {
                0 | 1 => len,
                2..=4 => len / 2,
                _ => 0,
            };
            if written > 0 {
                file.write_all_at(&content[start as usize..(start + written) as usize], start)
                    .unwrap();
            }
            SegmentProgress {
                start,
                end,
                written,
            }
        })
        .collect();
    let current: u64 = segments.iter().map(|s| s.written).sum();
    crate::xattr::write_resume(
        &out,
        &ResumeInfo {
            downloaded: current,
            total: content.len() as u64,
            etag: Some("\"test-etag\"".into()),
            last_modified: None,
            segments: Some(segments),
        },
    )
    .unwrap();
    drop(file);

    let (base, requests) = test_server::serve_with(
        vec![("/file".into(), content.clone())],
        ServeOptions::default(),
    );
    let seen = Arc::new(Mutex::new(Vec::new()));
    let record = seen.clone();
    Download::new(format!("{base}/file"))
        .output(out.to_string_lossy())
        .overwrite(OverwriteMode::Skip)
        .progress(move |p| record.lock().unwrap().push(p))
        .execute()
        .unwrap();

    assert_eq!(std::fs::read(&out).unwrap(), content);
    let requests = requests.lock().unwrap();
    let gets = requests.iter().filter(|r| r.starts_with("GET")).count();
    assert_eq!(
        gets, 6,
        "three partial and three untouched chunks: {requests:?}"
    );
    let seen = seen.lock().unwrap();
    assert!(
        seen.iter().any(
            |p| matches!(p, Progress::Resuming { current, .. } if *current == 14 * 1024 * 1024)
        ),
        "the resume point was not reported: {seen:?}"
    );
}

#[test]
fn plan_tolerates_a_huge_connection_count() {
    assert_eq!(plan(1024, usize::MAX).len(), 1);
}

#[test]
fn resume_state_with_gaps_or_disorder_is_refused() {
    let seg = |start, end, written| {
        SegmentProgress {
            start,
            end,
            written,
        }
    };
    let total = 100;

    // A gap no request would ever fill.
    assert!(plan_from_resume(total, &[seg(0, 49, 10), seg(60, 99, 0)]).is_none());
    // Out of order.
    assert!(plan_from_resume(total, &[seg(50, 99, 0), seg(0, 49, 10)]).is_none());
    // Coverage short of the resource.
    assert!(plan_from_resume(total, &[seg(0, 49, 10)]).is_none());
    // An exact tiling is still accepted.
    assert!(plan_from_resume(total, &[seg(0, 49, 10), seg(50, 99, 50)]).is_some());
}

#[test]
fn a_chunk_interrupted_twice_completes_on_its_final_attempt() {
    if !supports_xattrs() {
        return;
    }
    let content = body(16);
    let (base, requests) = test_server::serve_with(
        vec![("/file".into(), content.clone())],
        ServeOptions {
            // Chunks are 4 MiB here; a GET starting within the first
            // 1 MiB of a chunk is cut, so every chunk's first two
            // attempts (offsets +0, +1 MiB) drop and only its third
            // (+2 MiB) carries it home, whatever the worker schedule.
            truncate_periodic: Some((4 * 1024 * 1024, 1024 * 1024)),
            ..Default::default()
        },
    );
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("file");

    let result = Download::new(format!("{base}/file"))
        .output(out.to_string_lossy())
        .overwrite(OverwriteMode::Force)
        .connections(8)
        .execute();
    if let Err(err) = &result {
        eprintln!("ERR {err} REQUESTS {:?}", requests.lock().unwrap());
    }
    result.unwrap();

    assert_eq!(std::fs::read(&out).unwrap(), content);
    let requests = requests.lock().unwrap();
    let gets = requests.iter().filter(|r| r.starts_with("GET")).count();
    assert_eq!(
        gets, 12,
        "every chunk interrupted twice, whole on its third attempt: {requests:?}"
    );
}

#[test]
fn an_oversending_server_yields_the_exact_resource() {
    let content = body(16);
    let (base, _requests) = test_server::serve_with(
        vec![("/file".into(), content.clone())],
        ServeOptions {
            oversend: Some(8 * 1024 * 1024),
            ..Default::default()
        },
    );
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("file");

    Download::new(format!("{base}/file"))
        .output(out.to_string_lossy())
        .overwrite(OverwriteMode::Force)
        .execute()
        .unwrap();

    let downloaded = std::fs::read(&out).unwrap();
    assert_eq!(
        downloaded.len(),
        content.len(),
        "no overshoot bytes on disk"
    );
    assert_eq!(downloaded, content);
}

#[test]
fn a_resume_state_from_a_changed_resource_is_discarded() {
    if !supports_xattrs() {
        return;
    }
    let stale = body(16);
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("file");

    // Plant a half-finished 4-chunk download of a 16 MiB resource.
    let ranges = plan(stale.len() as u64, 8);
    assert_eq!(ranges.len(), 4);
    let plant = || {
        let file = std::fs::File::create(&out).unwrap();
        file.set_len(stale.len() as u64).unwrap();
        file.write_all_at(&stale[..ranges[0].1 as usize + 1], 0)
            .unwrap();
        let segments: Vec<SegmentProgress> = ranges
            .iter()
            .enumerate()
            .map(|(i, &(start, end))| {
                SegmentProgress {
                    start,
                    end,
                    written: if i == 0 { end - start + 1 } else { 0 },
                }
            })
            .collect();
        crate::xattr::write_resume(
            &out,
            &ResumeInfo {
                downloaded: segments[0].written,
                total: stale.len() as u64,
                etag: Some("\"test-etag\"".into()),
                last_modified: None,
                segments: Some(segments),
            },
        )
        .unwrap();
        drop(file);
    };

    // The resource grew since the state was written.
    let grew: Vec<u8> = body(32).into_iter().map(|b| !b).collect();
    plant();
    let base = test_server::serve(vec![("/file".into(), grew.clone())]);
    Download::new(format!("{base}/file"))
        .output(out.to_string_lossy())
        .overwrite(OverwriteMode::Skip)
        .execute()
        .unwrap();
    assert_eq!(std::fs::read(&out).unwrap(), grew);

    // The resource shrank since the state was written.
    let shrank: Vec<u8> = body(8).into_iter().map(|b| !b).collect();
    plant();
    let base = test_server::serve(vec![("/file".into(), shrank.clone())]);
    Download::new(format!("{base}/file"))
        .output(out.to_string_lossy())
        .overwrite(OverwriteMode::Skip)
        .execute()
        .unwrap();
    assert_eq!(std::fs::read(&out).unwrap(), shrank);
}

fn read_resume_segments(path: &std::path::Path) -> Option<Vec<SegmentProgress>> {
    crate::xattr::read_resume(path).and_then(|info| info.segments)
}
