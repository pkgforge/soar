use std::{
    fs,
    io::{BufRead as _, BufReader, Read as _, Seek as _, SeekFrom, Write as _},
    net::{TcpListener, TcpStream},
    thread,
};

use super::*;

fn target(urls: &[&str]) -> ZsyncTarget {
    ZsyncTarget {
        sha1: None,
        length: 0,
        filename: None,
        mtime: None,
        urls: urls.iter().map(|u| u.to_string()).collect(),
    }
}

#[test]
fn ensure_https_accepts_only_tls() {
    assert!(ensure_https("https://e.test/a.zsync", "feed").is_ok());
    assert!(ensure_https("HTTPS://e.test/a.zsync", "feed").is_ok());
    assert!(ensure_https("http://e.test/a.zsync", "feed").is_err());
    assert!(ensure_https("ftp://e.test/a.zsync", "feed").is_err());
    assert!(ensure_https("//e.test/a.zsync", "feed").is_err());
}

#[test]
fn artifact_urls_are_checked_only_when_absolute() {
    // Relative entries resolve against the control file's own location.
    assert!(ensure_artifact_urls_https(&["App.AppImage".to_string()]).is_ok());
    assert!(ensure_artifact_urls_https(&["https://e.test/App".to_string()]).is_ok());
    assert!(ensure_artifact_urls_https(&["http://e.test/App".to_string()]).is_err());
}

#[test]
fn a_cleartext_mirror_anywhere_in_the_list_is_rejected() {
    let urls = vec![
        "https://e.test/App".to_string(),
        "http://mirror.test/App".to_string(),
    ];
    assert!(ensure_artifact_urls_https(&urls).is_err());
}

#[test]
fn artifact_url_resolves_relative_against_the_feed() {
    let t = target(&["App-x86_64.AppImage"]);
    assert_eq!(
        t.artifact_url("https://e.test/rel/App.AppImage.zsync"),
        Some("https://e.test/rel/App-x86_64.AppImage".to_string())
    );
}

#[test]
fn artifact_url_keeps_an_absolute_https_entry() {
    let t = target(&["https://cdn.test/App.AppImage"]);
    assert_eq!(
        t.artifact_url("https://e.test/App.AppImage.zsync"),
        Some("https://cdn.test/App.AppImage".to_string())
    );
}

#[test]
fn artifact_url_refuses_to_redirect_to_cleartext() {
    let t = target(&["http://cdn.test/App.AppImage"]);
    assert_eq!(t.artifact_url("https://e.test/App.AppImage.zsync"), None);
}

#[test]
fn artifact_url_falls_back_to_the_feed_without_its_suffix() {
    let t = target(&[]);
    assert_eq!(
        t.artifact_url("https://e.test/App.AppImage.zsync"),
        Some("https://e.test/App.AppImage".to_string())
    );
    // The fallback inherits the feed's scheme, so a cleartext feed cannot
    // smuggle a cleartext artifact through it.
    assert_eq!(t.artifact_url("http://e.test/App.AppImage.zsync"), None);
}

#[test]
fn base_url_keeps_the_trailing_separator() {
    assert_eq!(
        base_url_of("https://e.test/rel/App.zsync"),
        "https://e.test/rel/"
    );
    assert_eq!(base_url_of("no-separator"), "");
}

#[test]
fn feed_beside_declines_a_cleartext_artifact() {
    // Rejected on scheme before any request is made.
    assert_eq!(feed_beside("http://e.test/App.AppImage"), None);
}

#[test]
fn fetch_target_rejects_a_cleartext_feed_before_fetching() {
    // The scheme is refused up front, so this never resolves the host: a
    // network attempt would report DNS rather than the rule below.
    let err = fetch_target("http://evil.test/App.AppImage.zsync").unwrap_err();
    assert!(
        matches!(&err, DownloadError::Zsync(m) if m.contains("https")),
        "expected a scheme error, got {err:?}"
    );
}

#[test]
fn download_rejects_a_cleartext_feed_before_fetching() {
    let out = std::path::PathBuf::from("/nonexistent/soar-zsync-test");
    let err = download(
        "http://e.test/App.AppImage.zsync",
        Path::new("/nonexistent/seed"),
        &out,
        None::<fn(Progress)>,
    )
    .unwrap_err();
    assert!(
        matches!(&err, DownloadError::Zsync(m) if m.contains("https")),
        "expected a scheme error, got {err:?}"
    );
    assert!(!out.exists());
}

// What follows drives a real transfer against a local server: a control
// file published beside its artifact, a relative `URL:` entry resolved
// against the feed's own location, and blocks fetched by range. The scheme
// rule is covered above; this covers the transfer that rule guards.

/// Bytes that repeat rarely, so blocks stay distinguishable.
fn artifact_bytes(len: usize, seed: u64) -> Vec<u8> {
    let mut state = seed;
    (0..len)
        .map(|_| {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            (state >> 33) as u8
        })
        .collect()
}

/// Serve `dir` with the range support zsync needs. Returns the bound port.
fn serve(dir: &Path) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let root = dir.to_path_buf();

    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let root = root.clone();
            thread::spawn(move || serve_one(stream, &root));
        }
    });

    port
}

fn serve_one(mut stream: TcpStream, root: &Path) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);

    let mut request_line = String::new();
    reader.read_line(&mut request_line)?;
    let Some(target) = request_line.split_whitespace().nth(1) else {
        return Ok(());
    };
    let target = target.trim_start_matches('/').to_string();

    let mut range = None;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        if let Some(value) = line.to_ascii_lowercase().strip_prefix("range:")
            && let Some((start, end)) = value.trim().trim_start_matches("bytes=").split_once('-')
        {
            range = Some((
                start.trim().parse::<u64>().unwrap_or(0),
                end.trim().parse::<u64>().ok(),
            ));
        }
    }

    let path = root.join(&target);
    if !path.starts_with(root) || !path.is_file() {
        stream.write_all(
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        )?;
        return Ok(());
    }

    let total = fs::metadata(&path)?.len();
    let mut file = fs::File::open(&path)?;

    match range {
        Some((start, end)) => {
            let end = end.unwrap_or(total - 1).min(total - 1);
            let len = end.saturating_sub(start) + 1;
            file.seek(SeekFrom::Start(start))?;
            let mut body = vec![0u8; len as usize];
            file.read_exact(&mut body)?;
            stream.write_all(
                format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{total}\r\nContent-Length: {len}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n"
                )
                .as_bytes(),
            )?;
            stream.write_all(&body)?;
        }
        None => {
            let mut body = Vec::new();
            file.read_to_end(&mut body)?;
            stream.write_all(
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {total}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n"
                )
                .as_bytes(),
            )?;
            stream.write_all(&body)?;
        }
    }
    stream.flush()
}

/// Publish an artifact and a control file naming it by a relative URL, the
/// way a release does.
fn publish(dir: &Path, name: &str, bytes: &[u8]) {
    let artifact = dir.join(name);
    fs::write(&artifact, bytes).unwrap();

    let mut source = fs::File::open(&artifact).unwrap();
    let control = ControlFile::generate(&mut source, name, name, Some(2048)).unwrap();

    let mut out = fs::File::create(dir.join(format!("{name}.zsync"))).unwrap();
    control.write(&mut out).unwrap();
}

#[test]
fn rebuilds_an_artifact_from_a_relative_feed() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = artifact_bytes(512 * 1024, 42);
    publish(dir.path(), "App-x86_64.AppImage", &bytes);

    let port = serve(dir.path());
    let feed = format!("http://127.0.0.1:{port}/App-x86_64.AppImage.zsync");

    // No seed, so every block comes off the wire: this is what proves the
    // relative entry resolved against the right base.
    let out = dir.path().join("rebuilt.AppImage");
    assemble(&feed, Path::new("/nonexistent"), &out, None::<fn(Progress)>).unwrap();

    assert_eq!(fs::read(&out).unwrap(), bytes, "rebuilt artifact differs");
}

#[test]
fn reuses_the_installed_copy_and_fetches_only_the_difference() {
    let dir = tempfile::tempdir().unwrap();

    let mut new = artifact_bytes(512 * 1024, 7);
    let seed = dir.path().join("installed.AppImage");
    fs::write(&seed, &new).unwrap();

    // A new release differing only at the front.
    new[..4096].copy_from_slice(&artifact_bytes(4096, 99));
    publish(dir.path(), "App-x86_64.AppImage", &new);

    let port = serve(dir.path());
    let feed = format!("http://127.0.0.1:{port}/App-x86_64.AppImage.zsync");

    let out = dir.path().join("rebuilt.AppImage");
    assemble(&feed, &seed, &out, None::<fn(Progress)>).unwrap();

    assert_eq!(fs::read(&out).unwrap(), new, "rebuilt artifact differs");
}

#[test]
fn a_substituted_artifact_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = artifact_bytes(128 * 1024, 3);
    publish(dir.path(), "App-x86_64.AppImage", &bytes);

    // Publish the control file, then swap the artifact underneath it.
    fs::write(
        dir.path().join("App-x86_64.AppImage"),
        artifact_bytes(128 * 1024, 4),
    )
    .unwrap();

    let port = serve(dir.path());
    let feed = format!("http://127.0.0.1:{port}/App-x86_64.AppImage.zsync");

    let out = dir.path().join("rebuilt.AppImage");
    let result = assemble(&feed, Path::new("/nonexistent"), &out, None::<fn(Progress)>);
    assert!(
        result.is_err(),
        "a substituted artifact must not be accepted"
    );
}
