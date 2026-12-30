use std::sync::Mutex;

use super::*;

#[test]
fn verify_or_remove_layer_accepts_correct_and_rejects_wrong() {
    use std::io::Write;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("layer.bin");
    {
        let mut f = File::create(&path).unwrap();
        f.write_all(b"layer-bytes").unwrap();
    }

    let mut hasher = Sha256::new();
    hasher.update(b"layer-bytes");
    let hex: String = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();

    assert!(verify_or_remove_layer(&path, &format!("sha256:{hex}")).is_ok());
    assert!(path.exists());

    match verify_or_remove_layer(&path, "sha256:00ff") {
        Err(DownloadError::DigestMismatch {
            ..
        }) => {}
        other => panic!("expected DigestMismatch, got {other:?}"),
    }
    assert!(!path.exists(), "file should be removed on digest mismatch");
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn layer(title: &str, bytes: &[u8]) -> OciLayer {
    OciLayer {
        media_type: "application/octet-stream".into(),
        digest: format!("sha256:{}", sha256_hex(bytes)),
        size: bytes.len() as u64,
        annotations: [("org.opencontainers.image.title".into(), title.into())].into(),
    }
}

/// Serves `layers` as blobs of `org/repo` and returns a downloader for it
/// that records every `Progress::Chunk` position.
fn serve_layers(layers: &[(&OciLayer, &[u8])]) -> (OciDownload, Arc<Mutex<Vec<u64>>>) {
    let routes = layers
        .iter()
        .map(|(layer, bytes)| {
            (
                format!("/v2/org/repo/blobs/{}", layer.digest),
                bytes.to_vec(),
            )
        })
        .collect();
    let base = crate::test_server::serve(routes);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let record = seen.clone();
    let dl = OciDownload::new("org/repo:tag")
        .api(format!("{base}/v2"))
        .progress(move |p| {
            if let Progress::Chunk {
                current, ..
            } = p
            {
                record.lock().unwrap().push(current);
            }
        });
    (dl, seen)
}

#[test]
fn sequential_progress_rises_across_layers() {
    let first = vec![1u8; 20_000];
    let second = vec![2u8; 30_000];
    let (l1, l2) = (layer("one", &first), layer("two", &second));
    let (dl, seen) = serve_layers(&[(&l1, &first), (&l2, &second)]);
    let dir = tempfile::tempdir().unwrap();

    dl.download_layers_sequential(&[&l1, &l2], dir.path())
        .unwrap();

    let seen = seen.lock().unwrap();
    assert!(seen.windows(2).all(|w| w[0] <= w[1]), "{seen:?}");
    assert_eq!(seen.last(), Some(&50_000));
    assert_eq!(std::fs::read(dir.path().join("two")).unwrap(), second);
}

#[test]
fn a_cached_layer_counts_toward_progress() {
    let first = vec![1u8; 20_000];
    let second = vec![2u8; 30_000];
    let (l1, l2) = (layer("one", &first), layer("two", &second));
    let (dl, seen) = serve_layers(&[(&l1, &first), (&l2, &second)]);
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("one"), &first).unwrap();

    dl.download_layers_sequential(&[&l1, &l2], dir.path())
        .unwrap();

    let seen = seen.lock().unwrap();
    assert_eq!(seen.first(), Some(&20_000));
    assert!(seen.windows(2).all(|w| w[0] <= w[1]), "{seen:?}");
    assert_eq!(seen.last(), Some(&50_000));
}

#[test]
fn a_tampered_cached_layer_is_fetched_again() {
    let bytes = b"tool";
    let l = layer("one", bytes);
    for parallel in [1, 3] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("one");
        std::fs::write(&path, b"mine").unwrap();
        let (dl, requests) = manifest_download(
            dir.path(),
            &[&l],
            &[(&l, bytes)],
            parallel,
            OverwriteMode::Skip,
        );
        dl.clone().execute_for_install(dir.path()).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        dl.execute_for_install(dir.path()).unwrap();
        assert_eq!(requests.lock().unwrap().len(), 3);
    }
}

#[test]
fn a_symlink_planted_at_a_layer_path_is_not_followed() {
    let first = vec![1u8; 20_000];
    let l1 = layer("one", &first);
    let (dl, _) = serve_layers(&[(&l1, &first)]);
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("target");
    std::os::unix::fs::symlink(&target, dir.path().join("one")).unwrap();

    assert!(dl.download_layers_sequential(&[&l1], dir.path()).is_err());
    assert!(!target.exists(), "the layer was written through the link");
}

fn manifest(layers: &[&OciLayer]) -> Vec<u8> {
    let layers: Vec<_> = layers
        .iter()
        .map(|l| {
            serde_json::json!({
                "mediaType": l.media_type,
                "digest": l.digest,
                "size": l.size,
                "annotations": l.annotations,
            })
        })
        .collect();
    serde_json::to_vec(&serde_json::json!({
        "mediaType": "application/vnd.oci.image.manifest.v1+json",
        "config": {"mediaType": "application/vnd.oci.image.config.v1+json", "digest": "sha256:00", "size": 2},
        "layers": layers,
    }))
    .unwrap()
}

/// Serves an image of `org/repo:tag` holding `layers`, with its manifest.
fn serve_image(layers: &[(&OciLayer, &[u8])]) -> String {
    let mut routes: Vec<(String, Vec<u8>)> = layers
        .iter()
        .map(|(layer, bytes)| {
            (
                format!("/v2/org/repo/blobs/{}", layer.digest),
                bytes.to_vec(),
            )
        })
        .collect();
    let only: Vec<_> = layers.iter().map(|(l, _)| *l).collect();
    routes.push(("/v2/org/repo/manifests/tag".into(), manifest(&only)));
    crate::test_server::serve(routes)
}

fn manifest_download(
    dir: &Path,
    layers: &[&OciLayer],
    blobs: &[(&OciLayer, &[u8])],
    parallel: usize,
    mode: OverwriteMode,
) -> (OciDownload, Arc<Mutex<Vec<String>>>) {
    let mut routes = vec![("/v2/org/repo/manifests/tag".to_string(), manifest(layers))];
    routes.extend(
        blobs
            .iter()
            .map(|(l, b)| (format!("/v2/org/repo/blobs/{}", l.digest), b.to_vec())),
    );
    let (base, requests) = crate::test_server::serve_with(routes, Default::default());
    (
        OciDownload::new("org/repo:tag")
            .api(format!("{base}/v2"))
            .output(dir.to_str().unwrap())
            .parallel(parallel)
            .overwrite(mode),
        requests,
    )
}

#[test]
fn manifest_skip_verifies_without_changing_existing_files_or_fetching_blobs() {
    let l = layer("nested/tool", b"tool");
    for parallel in [1, 3] {
        for old in [b"mine".as_slice(), b"longer", b"", b"tool"] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("tool");
            std::fs::write(&path, old).unwrap();
            let (dl, requests) = manifest_download(
                dir.path(),
                &[&l],
                &[(&l, b"tool")],
                parallel,
                OverwriteMode::Skip,
            );
            let result = dl.execute();
            assert_eq!(std::fs::read(&path).unwrap(), old);
            assert_eq!(requests.lock().unwrap().len(), 1);
            if old == b"tool" {
                assert_eq!(result.unwrap(), [path]);
            } else {
                assert!(result.is_err(), "{result:?}");
            }
        }
    }
}

#[test]
fn manifest_prompts_in_order_before_writing_any_layer() {
    use std::process::{Command, Stdio};
    if let Ok(answer) = std::env::var("SOAR_DL_TEST_MANIFEST_PROMPT") {
        let dir = tempfile::tempdir().unwrap();
        let first = layer("one", b"new");
        let second = layer("two", b"another");
        for name in ["one", "two"] {
            std::fs::write(dir.path().join(name), b"old").unwrap();
        }
        let (dl, requests) = manifest_download(
            dir.path(),
            &[&first, &second],
            &[(&first, b"new"), (&second, b"another")],
            std::env::var("SOAR_DL_TEST_PARALLEL")
                .unwrap()
                .parse()
                .unwrap(),
            OverwriteMode::Prompt,
        );
        let result = dl.execute();
        let accepted = answer == "yes";
        let expected: &[u8] = if accepted { b"new" } else { b"old" };
        assert_eq!(std::fs::read(dir.path().join("one")).unwrap(), expected);
        let expected: &[u8] = if accepted { b"another" } else { b"old" };
        assert_eq!(std::fs::read(dir.path().join("two")).unwrap(), expected);
        assert_eq!(result.is_ok(), accepted, "{result:?}");
        assert_eq!(requests.lock().unwrap().len(), if accepted { 3 } else { 1 });
        return;
    }
    for parallel in ["1", "3"] {
        for answer in ["n", "", "yes"] {
            let mut child = Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "oci::tests::manifest_prompts_in_order_before_writing_any_layer",
                    "--nocapture",
                ])
                .env("SOAR_DL_TEST_MANIFEST_PROMPT", answer)
                .env("SOAR_DL_TEST_PARALLEL", parallel)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            writeln!(child.stdin.as_mut().unwrap(), "y").unwrap();
            child
                .stdin
                .take()
                .unwrap()
                .write_all(answer.as_bytes())
                .unwrap();
            let result = child.wait_with_output().unwrap();
            let out = String::from_utf8_lossy(&result.stdout);
            assert!(result.status.success(), "{parallel} {answer:?}: {out}");
            assert_eq!(out.matches("Overwrite ").count(), 2, "{out}");
            assert!(
                out.find("/one?").unwrap() < out.find("/two?").unwrap(),
                "{out}"
            );
        }
    }
}

#[test]
fn manifest_force_publishes_only_the_verified_replacement() {
    use std::os::unix::fs::MetadataExt as _;
    let l = layer("tool", b"new");
    for parallel in [1, 3] {
        for (old, blob) in [
            (b"old".as_slice(), None),
            (b"old", Some(b"bad".as_slice())),
            (b"longer", Some(b"bad")),
            (b"old", Some(b"new")),
            (b"new", Some(b"new")),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("tool");
            let alias = dir.path().join("another");
            std::fs::write(&path, old).unwrap();
            std::fs::hard_link(&path, &alias).unwrap();
            let blobs: Vec<_> = blob.map(|b| (&l, b)).into_iter().collect();
            let (dl, requests) =
                manifest_download(dir.path(), &[&l], &blobs, parallel, OverwriteMode::Force);
            let result = dl.execute();
            assert_eq!(std::fs::read(&alias).unwrap(), old);
            let ok = blob == Some(b"new".as_slice());
            assert_eq!(std::fs::read(&path).unwrap(), if ok { b"new" } else { old });
            assert_eq!(
                path.metadata().unwrap().ino() != alias.metadata().unwrap().ino(),
                ok
            );
            assert_eq!(result.is_ok(), ok, "{result:?}");
            assert_eq!(requests.lock().unwrap().len(), 2);
            assert_eq!(dir.path().read_dir().unwrap().count(), 2);
        }
    }
}

#[test]
fn manifest_replacements_keep_ordinary_permissions_without_changing_hard_links() {
    let mode = |path: &Path| path.metadata().unwrap().permissions().mode() & 0o7777;
    for parallel in [1, 3] {
        for (blob, original, expected) in [
            (b"private".as_slice(), 0o600, 0o600),
            (b"#!/bin/sh\n", 0o700, 0o700),
            (b"replacement", 0o4700, 0o700),
            (b"\x7fELFpayload", 0o600, 0o755),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("tool");
            let alias = dir.path().join("alias");
            std::fs::write(&path, b"old").unwrap();
            std::fs::hard_link(&path, &alias).unwrap();
            std::fs::set_permissions(&path, Permissions::from_mode(original)).unwrap();
            let l = layer("tool", blob);
            let (dl, _) = manifest_download(
                dir.path(),
                &[&l],
                &[(&l, blob)],
                parallel,
                OverwriteMode::Force,
            );
            dl.execute().unwrap();
            assert_eq!(std::fs::read(&path).unwrap(), blob);
            assert_eq!(mode(&path), expected);
            assert_eq!(std::fs::read(&alias).unwrap(), b"old");
            assert_eq!(mode(&alias), original);
        }
    }
}

#[test]
fn manifest_interruption_preserves_the_previous_file() {
    let bytes = vec![42; 20_000];
    let l = layer("tool", &bytes);
    let (base, _) = crate::test_server::serve_with(
        vec![
            ("/v2/org/repo/manifests/tag".into(), manifest(&[&l])),
            (format!("/v2/org/repo/blobs/{}", l.digest), bytes),
        ],
        crate::test_server::ServeOptions {
            close_after_bytes: Some(5_000),
            ..Default::default()
        },
    );
    for parallel in [1, 3] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tool");
        std::fs::write(&path, b"keep me").unwrap();
        let result = OciDownload::new("org/repo:tag")
            .api(format!("{base}/v2"))
            .output(dir.path().to_str().unwrap())
            .parallel(parallel)
            .overwrite(OverwriteMode::Force)
            .execute();
        assert!(result.unwrap_err().is_transient());
        assert!(std::fs::read(&path).unwrap() == b"keep me");
        assert_eq!(dir.path().read_dir().unwrap().count(), 1);
    }
}

#[test]
fn manifest_rejects_duplicate_output_names_before_writing() {
    let a = layer("one/tool", b"one");
    let b = layer("other/tool", b"two");
    for parallel in [1, 3] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tool");
        std::fs::write(&path, b"mine").unwrap();
        let (dl, requests) = manifest_download(
            dir.path(),
            &[&a, &b],
            &[(&a, b"one"), (&b, b"two")],
            parallel,
            OverwriteMode::Force,
        );
        assert!(dl.execute().is_err());
        assert_eq!(std::fs::read(path).unwrap(), b"mine");
        assert_eq!(requests.lock().unwrap().len(), 1);
    }
}

#[test]
fn manifest_does_not_publish_over_a_different_file_than_the_one_checked() {
    let l = layer("tool", b"new");
    for parallel in [1, 3] {
        for existing in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("tool");
            let mode = if existing {
                std::fs::write(&path, b"previous").unwrap();
                OverwriteMode::Force
            } else {
                OverwriteMode::Skip
            };
            let (dl, _) = manifest_download(dir.path(), &[&l], &[(&l, b"new")], parallel, mode);
            let target = path.clone();
            let result = dl
                .progress(move |p| {
                    if matches!(p, Progress::Chunk { .. }) {
                        if target.exists() {
                            std::fs::rename(&target, target.with_extension("original")).unwrap();
                        }
                        std::fs::write(&target, b"mine").unwrap();
                    }
                })
                .execute();
            assert!(result.is_err());
            assert_eq!(std::fs::read(path).unwrap(), b"mine");
        }
    }
}

#[test]
fn manifest_single_layer_api_honors_skip_and_failed_force() {
    let l = layer("tool", b"new");
    for mode in [OverwriteMode::Skip, OverwriteMode::Force] {
        let (dl, _) = serve_layers(&[(&l, b"bad")]);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tool");
        std::fs::write(&path, b"old").unwrap();
        assert!(
            dl.overwrite(mode)
                .download_layer(&l, &path, &mut 0, l.size)
                .is_err()
        );
        assert_eq!(std::fs::read(path).unwrap(), b"old");
    }
}

#[test]
fn manifest_checkpoint_never_allows_an_unverified_replacement() {
    let l = layer("tool", b"complete");
    for parallel in [1, 3] {
        for (bytes, etag, segments) in [
            (b"com".as_slice(), "\"test-etag\"", None),
            (b"com", "invalid\netag", None),
            (b"userfile", "\"test-etag\"", Some(Vec::new())),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("tool");
            std::fs::write(&path, bytes).unwrap();
            let info = ResumeInfo {
                downloaded: 3,
                total: l.size,
                etag: Some(etag.into()),
                last_modified: None,
                segments,
            };
            if write_resume(&path, &info).is_err() {
                eprintln!("skipping: filesystem lacks user xattrs");
                return;
            }
            let (dl, requests) = manifest_download(
                dir.path(),
                &[&l],
                &[(&l, b"corrupt!")],
                parallel,
                OverwriteMode::Skip,
            );
            assert!(dl.execute().is_err());
            assert_eq!(std::fs::read(&path).unwrap(), bytes);
            assert_eq!(read_resume(&path).unwrap().downloaded, 3);
            let requests = requests.lock().unwrap();
            if bytes == b"com" && info.etag.as_deref() == Some("\"test-etag\"") {
                assert_eq!(requests.len(), 2);
                assert!(requests[1].contains("range=Some((3, None))"));
            } else {
                assert_eq!(requests.len(), 1);
            }
        }
    }
}

#[test]
fn manifest_implicit_resume_checks_every_byte_even_after_a_full_restart() {
    let l = layer("tool", b"complete");
    for parallel in [1, 3] {
        for etag in [
            None,
            Some("W/\"test-etag\""),
            Some("\"old\""),
            Some("\"test-etag\""),
        ] {
            for old in [b"comp", b"com!", b"mine"] {
                let dir = tempfile::tempdir().unwrap();
                let path = dir.path().join("tool");
                std::fs::write(&path, old).unwrap();
                let info = ResumeInfo {
                    downloaded: 3,
                    total: l.size,
                    etag: etag.map(str::to_owned),
                    last_modified: None,
                    segments: None,
                };
                if write_resume(&path, &info).is_err() {
                    eprintln!("skipping: filesystem lacks user xattrs");
                    return;
                }
                let (dl, requests) = manifest_download(
                    dir.path(),
                    &[&l],
                    &[(&l, b"complete")],
                    parallel,
                    OverwriteMode::Skip,
                );
                let result = dl.execute();
                if old == b"comp" {
                    result.unwrap();
                    assert_eq!(std::fs::read(&path).unwrap(), b"complete");
                    assert!(read_resume(&path).is_none());
                } else {
                    assert_eq!(std::fs::read(&path).unwrap(), old);
                    assert!(result.is_err());
                    assert_eq!(read_resume(&path).unwrap().downloaded, 3);
                }
                let requests = requests.lock().unwrap();
                assert_eq!(
                    requests[1].contains("range=Some((3, None))"),
                    etag.is_some_and(|tag| tag.starts_with('"'))
                );
                assert_eq!(requests.len(), if etag == Some("\"old\"") { 3 } else { 2 });
            }
        }
    }
}

fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(bytes).unwrap();
    encoder.finish().unwrap()
}

#[test]
fn manifest_rechecks_the_destination_before_extracting_a_layer() {
    let bytes = gzip(b"expanded");
    let l = layer("tool.gz", &bytes);
    for parallel in [1, 3] {
        for existing in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("tool.gz");
            if existing {
                std::fs::write(&path, b"original").unwrap();
                std::fs::hard_link(&path, dir.path().join("alias")).unwrap();
            }
            let (dl, _) = manifest_download(
                dir.path(),
                &[&l],
                &[(&l, &bytes)],
                parallel,
                OverwriteMode::Force,
            );
            let target = path.clone();
            let result = dl
                .extract(true)
                .progress(move |p| {
                    if matches!(p, Progress::Chunk { current, total } if current == total) {
                        if existing {
                            let other = target.with_extension("other");
                            std::fs::write(&other, b"other writer").unwrap();
                            std::fs::rename(&other, &target).unwrap();
                        } else {
                            std::os::unix::fs::symlink("missing", &target).unwrap();
                        }
                    }
                })
                .execute();
            assert!(result.is_err());
            assert!(!dir.path().join("tool").exists());
            if existing {
                assert_eq!(std::fs::read(path).unwrap(), b"other writer");
                assert_eq!(
                    std::fs::read(dir.path().join("alias")).unwrap(),
                    b"original"
                );
            } else {
                assert_eq!(path.read_link().unwrap(), Path::new("missing"));
            }
        }
    }
}

#[test]
fn manifest_extraction_reserves_existing_and_planned_layer_names() {
    let archive = gzip(b"expanded");
    let source = layer("tool.gz", &archive);
    let reused = layer("tool", b"original");
    for parallel in [1, 3] {
        for separate in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let dest = dir.path().join("tool");
            std::fs::write(&dest, b"original").unwrap();
            let (dl, _) = manifest_download(
                dir.path(),
                &[&reused, &source],
                &[(&source, &archive)],
                parallel,
                OverwriteMode::Skip,
            );
            let extracted = dir.path().join("unpacked");
            let dl = if separate {
                dl.extract_to(&extracted)
            } else {
                dl
            };
            let result = dl.extract(true).execute();
            assert_eq!(std::fs::read(&dest).unwrap(), b"original");
            if separate {
                result.unwrap();
                assert_eq!(std::fs::read(extracted.join("tool")).unwrap(), b"expanded");
            } else {
                assert!(result.is_err());
                assert!(!dir.path().join("tool.gz").exists());
            }
        }
    }
}

#[test]
fn manifest_extraction_replaces_earlier_members_only_when_forced() {
    let archive = gzip(b"expanded");
    let source = layer("tool.gz", &archive);
    for parallel in [1, 3] {
        for mode in [OverwriteMode::Force, OverwriteMode::Skip] {
            let dir = tempfile::tempdir().unwrap();
            let member = dir.path().join("tool");
            std::fs::write(&member, b"earlier").unwrap();
            let (dl, _) = manifest_download(
                dir.path(),
                &[&source],
                &[(&source, &archive)],
                parallel,
                mode,
            );
            let result = dl.extract(true).execute();
            if mode == OverwriteMode::Force {
                result.unwrap();
                assert_eq!(std::fs::read(&member).unwrap(), b"expanded");
            } else {
                assert!(result.is_err());
                assert_eq!(std::fs::read(&member).unwrap(), b"earlier");
            }
        }
    }
}

#[test]
fn manifest_extraction_never_overwrites_its_own_layer() {
    let archive = gzip(b"expanded");
    let source = layer("tool", &archive);
    for parallel in [1, 3] {
        for existing in [true, false] {
            let dir = tempfile::tempdir().unwrap();
            let dest = dir.path().join("tool");
            if existing {
                std::fs::write(&dest, b"original").unwrap();
            }
            let (dl, _) = manifest_download(
                dir.path(),
                &[&source],
                &[(&source, &archive)],
                parallel,
                OverwriteMode::Force,
            );
            assert!(dl.extract(true).execute().is_err());
            if existing {
                assert_eq!(std::fs::read(&dest).unwrap(), b"original");
            } else {
                assert!(!dest.exists());
            }
        }
    }
}

#[test]
fn manifest_rechecks_hits_after_the_rest_of_the_batch() {
    let one = layer("one", b"one");
    let two = layer("two", b"two");
    for parallel in [1, 3] {
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("one");
        std::fs::write(&dest, b"one").unwrap();
        let (dl, _) = manifest_download(
            dir.path(),
            &[&one, &two],
            &[(&two, b"two")],
            parallel,
            OverwriteMode::Skip,
        );
        let target = dest.clone();
        let result = dl
            .progress(move |p| {
                if matches!(
                    p,
                    Progress::Chunk {
                        current: 6,
                        ..
                    }
                ) {
                    std::fs::write(&target, b"new").unwrap();
                }
            })
            .execute();
        assert!(result.is_err());
        assert_eq!(std::fs::read(dest).unwrap(), b"new");
    }
}

#[test]
fn manifest_extraction_checks_aliases_and_never_creates_a_reserved_directory() {
    let archive = gzip(b"payload");
    let source = layer("item.gz", &archive);
    for parallel in [1, 3] {
        for nested in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let output = dir.path().join("downloads");
            std::fs::create_dir(&output).unwrap();
            let alias = dir.path().join("alias");
            std::os::unix::fs::symlink(&output, &alias).unwrap();
            let (dl, requests) = manifest_download(
                &output,
                &[&source],
                &[(&source, &archive)],
                parallel,
                OverwriteMode::Skip,
            );
            let dest = if nested {
                alias.join("item.gz/subdir")
            } else {
                std::fs::write(output.join("item"), b"mine").unwrap();
                alias
            };
            assert!(dl.extract(true).extract_to(dest).execute().is_err());
            assert!(!output.join("item.gz").exists());
            if nested {
                assert_eq!(requests.lock().unwrap().len(), 1);
            } else {
                assert_eq!(std::fs::read(output.join("item")).unwrap(), b"mine");
            }
        }
    }
}

#[test]
fn manifest_archives_share_real_directories_without_replacing_files() {
    // A one-byte USTAR member, with no external tar command or test dependency.
    fn tar(name: &[u8]) -> Vec<u8> {
        let mut data = vec![0; 2048];
        data[..name.len()].copy_from_slice(name);
        data[100..108].copy_from_slice(b"0000644\0");
        data[124..136].copy_from_slice(b"00000000001\0");
        data[136..148].copy_from_slice(b"00000000000\0");
        data[148..156].fill(b' ');
        data[156] = b'0';
        data[257..265].copy_from_slice(b"ustar\x0000");
        let sum: u32 = data[..512].iter().map(|b| u32::from(*b)).sum();
        data[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        data[512] = b'x';
        data
    }
    let a = tar(b"shared/a");
    let b = tar(b"shared/b");
    let one = layer("one.tar", &a);
    let two = layer("two.tar", &b);
    for parallel in [1, 3] {
        for prior in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let shared = dir.path().join("shared");
            if prior {
                std::fs::create_dir(&shared).unwrap();
                std::fs::write(shared.join("mine"), b"keep").unwrap();
            }
            let (dl, _) = manifest_download(
                dir.path(),
                &[&one, &two],
                &[(&one, &a), (&two, &b)],
                parallel,
                OverwriteMode::Skip,
            );
            dl.extract(true).execute().unwrap();
            assert_eq!(std::fs::read(shared.join("a")).unwrap(), b"x");
            assert_eq!(std::fs::read(shared.join("b")).unwrap(), b"x");
            if prior {
                assert_eq!(std::fs::read(shared.join("mine")).unwrap(), b"keep");
            }
        }
    }
}

fn image_layers() -> Vec<(OciLayer, Vec<u8>)> {
    [
        ("tool", 1u8, 40_000),
        ("tool.png", 2, 9_000),
        ("tool.log", 3, 12_000),
        ("extra", 4, 30_000),
    ]
    .into_iter()
    .map(|(title, byte, len)| {
        let bytes = vec![byte; len];
        (layer(title, &bytes), bytes)
    })
    .collect()
}

fn run_image(parallel: usize, filter: Option<&str>) {
    let layers = image_layers();
    let served: Vec<_> = layers.iter().map(|(l, b)| (l, b.as_slice())).collect();
    let base = serve_image(&served);
    let dir = tempfile::tempdir().unwrap();

    let seen = Arc::new(Mutex::new(Vec::new()));
    let record = seen.clone();
    let mut dl = OciDownload::new("org/repo:tag")
        .api(format!("{base}/v2"))
        .output(dir.path().to_string_lossy())
        .parallel(parallel)
        .progress(move |p| record.lock().unwrap().push(p));
    if let Some(glob) = filter {
        dl = dl.filter(Filter {
            globs: vec![glob.to_string()],
            ..Default::default()
        });
    }

    let mut paths = dl.execute().unwrap();
    paths.sort();

    let wanted: Vec<_> = layers
        .iter()
        .filter(|(l, _)| filter.is_none_or(|g| fast_glob::glob_match(g, l.title().unwrap())))
        .collect();
    let mut expected: Vec<_> = wanted
        .iter()
        .map(|(l, _)| dir.path().join(l.title().unwrap()))
        .collect();
    expected.sort();
    assert_eq!(paths, expected);
    for (l, bytes) in &wanted {
        assert_eq!(
            &std::fs::read(dir.path().join(l.title().unwrap())).unwrap(),
            bytes
        );
    }
    for (l, _) in layers
        .iter()
        .filter(|(l, _)| !wanted.iter().any(|(w, _)| w.digest == l.digest))
    {
        assert!(!dir.path().join(l.title().unwrap()).exists());
    }

    let total: u64 = wanted.iter().map(|(l, _)| l.size).sum();
    let seen = seen.lock().unwrap();
    let chunks: Vec<u64> = seen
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
    assert_eq!(chunks.iter().max(), Some(&total));
    assert!(matches!(seen.last(), Some(Progress::Complete { total: t }) if *t == total));
}

#[test]
fn an_image_downloads_sequentially() {
    run_image(1, None);
}

#[test]
fn an_image_downloads_in_parallel() {
    run_image(3, None);
}

#[test]
fn a_filter_picks_layers_in_parallel() {
    run_image(4, Some("tool*"));
}

#[test]
fn a_filter_matching_nothing_is_layer_not_found() {
    let layers = image_layers();
    let served: Vec<_> = layers.iter().map(|(l, b)| (l, b.as_slice())).collect();
    let base = serve_image(&served);
    let dir = tempfile::tempdir().unwrap();
    let err = OciDownload::new("org/repo:tag")
        .api(format!("{base}/v2"))
        .output(dir.path().to_string_lossy())
        .filter(Filter {
            globs: vec!["nothing*".into()],
            ..Default::default()
        })
        .execute()
        .unwrap_err();
    assert!(matches!(err, DownloadError::LayerNotFound), "{err:?}");
}

#[test]
fn a_parallel_failure_reports_the_layer_and_keeps_the_rest() {
    let layers = image_layers();
    let (bad, _) = &layers[1];
    let served: Vec<_> = layers
        .iter()
        .filter(|(l, _)| l.digest != bad.digest)
        .map(|(l, b)| (l, b.as_slice()))
        .collect();
    let mut routes: Vec<(String, Vec<u8>)> = served
        .iter()
        .map(|(l, b)| (format!("/v2/org/repo/blobs/{}", l.digest), b.to_vec()))
        .collect();
    let all: Vec<_> = layers.iter().map(|(l, _)| l).collect();
    routes.push(("/v2/org/repo/manifests/tag".into(), manifest(&all)));
    let base = crate::test_server::serve(routes);
    let dir = tempfile::tempdir().unwrap();

    let err = OciDownload::new("org/repo:tag")
        .api(format!("{base}/v2"))
        .output(dir.path().to_string_lossy())
        .parallel(4)
        .execute()
        .unwrap_err();
    match err {
        DownloadError::Multiple {
            errors,
            transient,
        } => {
            assert_eq!(errors.len(), 1, "{errors:?}");
            assert!(errors[0].starts_with("tool.png:"), "{errors:?}");
            assert!(!transient, "a 404 is not worth retrying");
        }
        other => panic!("expected Multiple, got {other:?}"),
    }
    assert!(dir.path().join("tool").exists());
}

#[test]
fn a_parallel_batch_that_failed_on_the_server_is_retried() {
    let layers = image_layers();
    let all: Vec<_> = layers.iter().map(|(l, _)| l).collect();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let body = manifest(&all);
    thread::spawn(move || {
        use std::io::{BufRead, BufReader};
        for mut stream in listener.incoming().flatten() {
            let mut line = String::new();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            reader.read_line(&mut line).unwrap();
            while reader.read_line(&mut String::new()).unwrap_or(0) > 2 {}
            let reply = if line.contains("/manifests/") {
                let mut reply = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                )
                .into_bytes();
                reply.extend_from_slice(&body);
                reply
            } else {
                b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_vec()
            };
            let _ = stream.write_all(&reply);
        }
    });
    let dir = tempfile::tempdir().unwrap();

    let err = OciDownload::new("org/repo:tag")
        .api(format!("http://{addr}/v2"))
        .output(dir.path().to_string_lossy())
        .parallel(4)
        .execute()
        .unwrap_err();
    assert!(
        matches!(
            err,
            DownloadError::Multiple {
                transient: true,
                ..
            }
        ),
        "{err:?}"
    );
    assert!(err.is_transient());
}

#[test]
fn a_layer_resumes_from_its_checkpoint() {
    let bytes: Vec<u8> = (0..50_000u32).map(|i| (i % 253) as u8).collect();
    let l1 = layer("one", &bytes);
    let (dl, _) = serve_layers(&[(&l1, &bytes)]);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("one");
    std::fs::write(&path, &bytes[..30_000]).unwrap();
    let info = ResumeInfo {
        downloaded: 20_000,
        total: bytes.len() as u64,
        etag: Some("\"test-etag\"".into()),
        last_modified: None,
        segments: None,
    };
    if write_resume(&path, &info).is_err() {
        eprintln!("skipping: filesystem lacks user xattrs");
        return;
    }

    let resumed = Arc::new(Mutex::new(None));
    let seen = resumed.clone();
    let dl = dl.progress(move |p| {
        if let Progress::Resuming {
            current, ..
        } = p
        {
            *seen.lock().unwrap() = Some(current);
        }
    });
    let mut downloaded = 0;
    dl.download_layer(&l1, &path, &mut downloaded, l1.size)
        .unwrap();

    assert_eq!(*resumed.lock().unwrap(), Some(20_000));
    assert_eq!(downloaded, 50_000);
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert!(crate::xattr::read_resume(&path).is_none());
}

#[test]
fn unvalidated_layer_checkpoint_restarts_without_a_range() {
    let bytes = vec![7u8; 50_000];
    let layer = layer("one", &bytes);
    for etag in [None, Some("W/\"test-etag\"".to_string())] {
        let (base, requests) = crate::test_server::serve_with(
            vec![(
                format!("/v2/org/repo/blobs/{}", layer.digest),
                bytes.clone(),
            )],
            Default::default(),
        );
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("one");
        std::fs::write(&path, &bytes[..20_000]).unwrap();
        if write_resume(
            &path,
            &ResumeInfo {
                downloaded: 20_000,
                total: bytes.len() as u64,
                etag,
                last_modified: None,
                segments: None,
            },
        )
        .is_err()
        {
            eprintln!("skipping: filesystem lacks user xattrs");
            return;
        }
        let dl = OciDownload::new("org/repo:tag").api(format!("{base}/v2"));
        dl.download_layer(&layer, &path, &mut 0, layer.size)
            .unwrap();
        assert_eq!(std::fs::read(path).unwrap(), bytes);
        assert!(
            requests
                .lock()
                .unwrap()
                .iter()
                .all(|r| r.contains("range=None"))
        );
    }
}

#[test]
fn segmented_layer_checkpoint_in_install_cache_restarts_and_clears_stale_state() {
    let bytes = vec![7u8; 50_000];
    let layer = layer("one", &bytes);
    let (base, requests) = crate::test_server::serve_with(
        vec![
            ("/v2/org/repo/manifests/tag".into(), manifest(&[&layer])),
            (
                format!("/v2/org/repo/blobs/{}", layer.digest),
                bytes.clone(),
            ),
        ],
        crate::test_server::ServeOptions {
            close_after_bytes: Some(10_000),
            ..Default::default()
        },
    );
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("one");
    std::fs::write(&path, vec![0u8; bytes.len()]).unwrap();
    let info = ResumeInfo {
        downloaded: 20_000,
        total: bytes.len() as u64,
        etag: Some("\"test-etag\"".into()),
        last_modified: None,
        segments: Some(vec![crate::types::SegmentProgress {
            start: 25_000,
            end: 49_999,
            written: 20_000,
        }]),
    };
    if write_resume(&path, &info).is_err() {
        eprintln!("skipping: filesystem lacks user xattrs");
        return;
    }
    let dl = OciDownload::new("org/repo:tag").api(format!("{base}/v2"));
    assert!(dl.execute_for_install(dir.path()).is_err());
    assert!(crate::xattr::read_resume(&path).is_none());
    assert!(
        requests
            .lock()
            .unwrap()
            .iter()
            .all(|r| r.contains("range=None"))
    );
}

#[test]
fn resumed_layer_checkpoint_keeps_etag_when_response_omits_it() {
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
    };

    let bytes = vec![3u8; 3 * 1024 * 1024];
    let layer = layer("one", &bytes);
    let offset = 100_000;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("one");
    std::fs::write(&path, &bytes[..offset]).unwrap();
    std::fs::set_permissions(&path, Permissions::from_mode(0o700)).unwrap();
    let info = ResumeInfo {
        downloaded: offset as u64,
        total: bytes.len() as u64,
        etag: Some("\"test-etag\"".into()),
        last_modified: None,
        segments: None,
    };
    if write_resume(&path, &info).is_err() {
        eprintln!("skipping: filesystem lacks user xattrs");
        return;
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let total = bytes.len();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut headers = String::new();
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            if line == "\r\n" || line.is_empty() {
                break;
            }
            headers.push_str(&line.to_ascii_lowercase());
        }
        assert!(
            headers.contains(&format!("range: bytes={offset}-")),
            "{headers}"
        );
        assert!(headers.contains("if-range: \"test-etag\""), "{headers}");
        write!(stream, "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {offset}-{}/{total}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", total - 1, total - offset).unwrap();
        stream
            .write_all(&bytes[offset..offset + 1_200_000])
            .unwrap();
    });
    let dl = OciDownload::new("org/repo:tag").api(format!("http://{addr}/v2"));
    assert!(
        dl.download_layer(&layer, &path, &mut 0, layer.size)
            .is_err()
    );
    server.join().unwrap();
    let checkpoint = crate::xattr::read_resume(&path).unwrap();
    assert!(checkpoint.downloaded >= 1024 * 1024);
    assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o700);
    assert_eq!(checkpoint.etag.as_deref(), Some("\"test-etag\""));
    assert!(checkpoint.segments.is_none());
}

#[test]
fn direct_blob_connections_control_segmentation() {
    let probe = tempfile::NamedTempFile::new().unwrap();
    if write_resume(
        probe.path(),
        &ResumeInfo {
            downloaded: 0,
            total: 0,
            etag: None,
            last_modified: None,
            segments: None,
        },
    )
    .is_err()
    {
        eprintln!("skipping: filesystem lacks user xattrs");
        return;
    }
    let bytes = vec![5u8; 8 * 1024 * 1024];
    let digest = format!("sha256:{}", sha256_hex(&bytes));
    for connections in [1, 2] {
        let (base, requests) = crate::test_server::serve_with(
            vec![(format!("/v2/org/repo/blobs/{digest}"), bytes.clone())],
            Default::default(),
        );
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("blob");
        OciDownload::new(format!("org/repo@{digest}").as_str())
            .api(format!("{base}/v2"))
            .output(path.to_string_lossy())
            .connections(connections)
            .execute()
            .unwrap();
        assert_eq!(std::fs::read(path).unwrap(), bytes);
        let requests = requests.lock().unwrap();
        let ranged = requests
            .iter()
            .filter(|r| r.starts_with("GET ") && r.contains("range=Some"))
            .count();
        if connections == 1 {
            assert_eq!(ranged, 0, "{requests:?}");
        } else {
            assert!(ranged >= 2, "{requests:?}");
        }
    }
    assert_eq!(
        OciDownload::new("org/repo:tag").connections(0).connections,
        Some(1)
    );
}

#[test]
fn a_blob_lands_in_an_output_directory_under_the_package_name() {
    let bytes = vec![5u8; 25_000];
    let digest = format!("sha256:{}", sha256_hex(&bytes));
    let base = crate::test_server::serve(vec![(
        format!("/v2/org/repo/blobs/{digest}"),
        bytes.clone(),
    )]);
    let dir = tempfile::tempdir().unwrap();

    let paths = OciDownload::new(format!("org/repo@{digest}").as_str())
        .api(format!("{base}/v2"))
        .output(dir.path().to_string_lossy())
        .overwrite(OverwriteMode::Force)
        .execute()
        .unwrap();
    assert_eq!(paths, vec![dir.path().join("repo")]);
    assert_eq!(std::fs::read(&paths[0]).unwrap(), bytes);
}

#[test]
fn a_blob_whose_package_names_a_parent_directory_is_refused() {
    let digest = format!("sha256:{}", sha256_hex(b"blob"));
    let dir = tempfile::tempdir().unwrap();
    let output = dir.path().join("out");
    std::fs::create_dir(&output).unwrap();
    let blob = OciDownload::new(format!("127.0.0.1:9/a/..@{digest}").as_str());

    for blob in [
        blob.clone(),
        blob.clone().output(output.to_string_lossy()),
        blob.output(format!("{}/", output.display())),
    ] {
        let result = blob.overwrite(OverwriteMode::Force).execute();
        assert!(
            matches!(result, Err(DownloadError::UnsafeLayerPath { .. })),
            "{result:?}"
        );
    }
}

fn check_preserved_blob(mode: OverwriteMode, local: &[u8]) {
    let remote = b"blob";
    let digest = format!("sha256:{}", sha256_hex(remote));
    let (base, requests) = crate::test_server::serve_with(
        vec![(format!("/v2/org/repo/blobs/{digest}"), remote.to_vec())],
        Default::default(),
    );
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("repo");
    std::fs::write(&path, local).unwrap();
    let result = OciDownload::new(format!("org/repo@{digest}").as_str())
        .api(format!("{base}/v2"))
        .output(dir.path().to_string_lossy())
        .overwrite(mode)
        .execute();

    assert_eq!(std::fs::read(&path).unwrap(), local);
    if local == remote {
        assert_eq!(result.unwrap(), [path]);
    } else {
        assert!(
            matches!(result, Err(DownloadError::DigestMismatch { .. })),
            "{result:?}"
        );
    }
    assert!(requests.lock().unwrap().is_empty());
}

#[test]
fn skipping_a_blob_checks_the_digest_without_replacing_different_bytes() {
    check_preserved_blob(OverwriteMode::Skip, b"mine");
}

#[test]
fn skipping_a_blob_keeps_a_file_of_another_size() {
    check_preserved_blob(OverwriteMode::Skip, b"my file");
}

#[test]
fn skipping_a_matching_blob_needs_no_remote_size_check() {
    check_preserved_blob(OverwriteMode::Skip, b"blob");
}

fn check_blob_replacement(mode: OverwriteMode) {
    let expected = b"good";
    let digest = format!("sha256:{}", sha256_hex(expected));
    for remote in [b"bad!", expected] {
        let base = crate::test_server::serve(vec![(
            format!("/v2/org/repo/blobs/{digest}"),
            remote.to_vec(),
        )]);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("repo");
        std::fs::write(&path, b"mine").unwrap();
        std::fs::set_permissions(&path, Permissions::from_mode(0o750)).unwrap();
        let result = OciDownload::new(format!("org/repo@{digest}").as_str())
            .api(format!("{base}/v2"))
            .output(path.to_string_lossy())
            .connections(1)
            .overwrite(mode)
            .execute();

        if remote == expected {
            assert_eq!(result.unwrap(), std::slice::from_ref(&path));
            assert_eq!(std::fs::read(&path).unwrap(), expected);
        } else {
            assert!(
                matches!(result, Err(DownloadError::DigestMismatch { got, .. }) if got == sha256_hex(remote))
            );
            assert_eq!(std::fs::read(&path).unwrap(), b"mine");
        }
        assert_eq!(
            path.metadata().unwrap().permissions().mode() & 0o7777,
            0o750
        );
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}

#[test]
fn forced_blob_overwrite_publishes_only_verified_bytes() {
    check_blob_replacement(OverwriteMode::Force);
}

fn check_blob_retry(changed: bool) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("blob");
    std::fs::write(&path, b"mine").unwrap();
    let (dl, requests) = interrupted_blob(&path, None);
    let mut attempt = dl.overwrite(OverwriteMode::Prompt).into_attempts();
    assert!(attempt().unwrap_err().is_transient());
    assert_eq!(std::fs::read(&path).unwrap(), b"mine");

    if changed {
        let other = dir.path().join("other");
        std::fs::write(&other, b"new owner").unwrap();
        std::fs::rename(&other, &path).unwrap();
        assert!(matches!(attempt(), Err(DownloadError::Io(_))));
        assert_eq!(std::fs::read(&path).unwrap(), b"new owner");
        assert_eq!(requests.lock().unwrap().len(), 1);
    } else {
        attempt().unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"complete");
        assert_eq!(requests.lock().unwrap().len(), 2);
    }
}

#[test]
fn prompted_blob_overwrite_preserves_the_file_until_verified() {
    use std::process::{Command, Stdio};

    // Exercise both decisions and EOF without sharing stdin with other tests.
    if let Ok(case) = std::env::var("SOAR_DL_TEST_BLOB_PROMPT") {
        match case.as_str() {
            "accept" => check_blob_replacement(OverwriteMode::Prompt),
            "retry" => check_blob_retry(false),
            "changed" => check_blob_retry(true),
            _ => check_preserved_blob(OverwriteMode::Prompt, b"mine"),
        }
        return;
    }
    for (case, answer) in [
        ("decline", "n\n"),
        ("eof", ""),
        ("accept", "y\ny\n"),
        ("retry", "y\n"),
        ("changed", "y\n"),
    ] {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "oci::tests::prompted_blob_overwrite_preserves_the_file_until_verified",
                "--nocapture",
            ])
            .env("SOAR_DL_TEST_BLOB_PROMPT", case)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(answer.as_bytes())
            .unwrap();
        let output = child.wait_with_output().unwrap();
        let out = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success()
                && out.matches("Overwrite ").count() == if case == "accept" { 2 } else { 1 },
            "{case}: {out}"
        );
    }
}

fn check_cached_blob(existing: &[u8]) {
    let bytes = b"complete";
    let digest = format!("sha256:{}", sha256_hex(bytes));
    let (base, requests) = crate::test_server::serve_with(
        vec![(format!("/v2/org/repo/blobs/{digest}"), bytes.to_vec())],
        Default::default(),
    );
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("repo");
    std::fs::write(&path, existing).unwrap();
    let download = OciDownload::new(format!("org/repo@{digest}").as_str())
        .api(format!("{base}/v2"))
        .connections(1);

    assert_eq!(
        download.clone().execute_for_install(dir.path()).unwrap(),
        std::slice::from_ref(&path)
    );
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert_eq!(requests.lock().unwrap().len(), 1);
    // The completed cache entry is reusable without a second transfer.
    assert_eq!(download.execute_for_install(dir.path()).unwrap(), [path]);
    assert_eq!(requests.lock().unwrap().len(), 1);
}

#[test]
fn a_cached_blob_without_a_resume_marker_recovers_from_an_interrupted_write() {
    check_cached_blob(b"comp");
}

#[test]
fn a_cached_blob_of_the_right_size_still_needs_the_right_digest() {
    check_cached_blob(b"mismatch");
}

#[test]
fn a_file_blocking_the_blob_cache_directory_is_not_a_cache_entry() {
    let dir = tempfile::tempdir().unwrap();
    let occupied = dir.path().join("occupied");
    std::fs::write(&occupied, b"mine").unwrap();
    let (base, requests) = crate::test_server::serve_with(vec![], Default::default());

    let result = OciDownload::new("org/repo@sha256:deadbeef")
        .api(format!("{base}/v2"))
        .execute_for_install(&occupied);

    assert_eq!(std::fs::read(&occupied).unwrap(), b"mine");
    assert!(matches!(result, Err(DownloadError::Io(_))), "{result:?}");
    assert!(requests.lock().unwrap().is_empty());
}

#[test]
fn a_lossy_alias_is_never_used_for_an_install_cache() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt as _};

    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join(OsStr::from_bytes(b"cache-\xff"));
    let other = dir.path().join("cache-\u{fffd}");
    std::fs::write(&other, b"mine").unwrap();
    let (base, requests) = crate::test_server::serve_with(vec![], Default::default());
    let result = OciDownload::new("org/repo@sha256:deadbeef")
        .api(format!("{base}/v2"))
        .execute_for_install(&cache);

    assert_eq!(std::fs::read(other).unwrap(), b"mine");
    assert!(!cache.exists());
    assert!(
        matches!(result, Err(DownloadError::Io(e)) if e.kind() == std::io::ErrorKind::InvalidInput)
    );
    assert!(requests.lock().unwrap().is_empty());
}

#[test]
fn a_replaced_blob_cache_directory_is_not_a_download_target() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let target = cache.clone();
    let (base, requests) = crate::test_server::serve_with(vec![], Default::default());
    let result = OciDownload::new("org/repo@sha256:deadbeef")
        .api(format!("{base}/v2"))
        .progress(move |event| {
            if matches!(event, Progress::Preparing) && target.is_dir() {
                std::fs::remove_dir(&target).unwrap();
                std::fs::write(&target, b"mine").unwrap();
            }
        })
        .execute_for_install(&cache);

    assert_eq!(std::fs::read(cache).unwrap(), b"mine");
    assert!(matches!(result, Err(DownloadError::Io(_))), "{result:?}");
    assert!(requests.lock().unwrap().is_empty());
}

fn interrupted_blob(path: &Path, etag: Option<&str>) -> (OciDownload, Arc<Mutex<Vec<String>>>) {
    let bytes = b"complete";
    let digest = format!("sha256:{}", sha256_hex(bytes));
    let (base, requests) = crate::test_server::serve_with(
        vec![(format!("/v2/org/repo/blobs/{digest}"), bytes.to_vec())],
        crate::test_server::ServeOptions {
            etag: etag.map(String::from),
            close_first_get_after: Some(3),
            ..Default::default()
        },
    );
    let dl = OciDownload::new(format!("org/repo@{digest}").as_str())
        .api(format!("{base}/v2"))
        .output(path.to_string_lossy())
        .connections(1)
        .overwrite(OverwriteMode::Skip);
    (dl, requests)
}

#[test]
fn an_early_blob_disconnect_can_be_retried_with_skip_existing() {
    for etag in [Some("\"version\""), None] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("blob");
        let (dl, requests) = interrupted_blob(&path, etag);
        assert!(dl.clone().execute().unwrap_err().is_transient());
        if matches!(crate::xattr::resume_bytes(&File::open(&path).unwrap()), Err(e) if e.kind() == std::io::ErrorKind::Unsupported)
        {
            assert!(matches!(
                dl.execute(),
                Err(DownloadError::DigestMismatch { .. })
            ));
            assert_eq!(std::fs::read(&path).unwrap(), b"com");
            assert_eq!(requests.lock().unwrap().len(), 1);
            continue;
        }

        dl.execute().unwrap();

        assert_eq!(std::fs::read(&path).unwrap(), b"complete");
        assert!(read_usable_resume(&path).is_none());
        let requests = requests.lock().unwrap();
        assert_eq!(requests.len(), 2, "{requests:?}");
        assert_eq!(
            requests[1].contains("range=Some((3, None))"),
            etag.is_some()
        );
    }
}

#[test]
fn an_early_blob_disconnect_never_marks_a_replacement_file_for_retry() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("blob");
    let partial = dir.path().join("moved");
    let (dl, requests) = interrupted_blob(&path, Some("\"version\""));
    let original = path.clone();
    let moved = partial.clone();
    let dl = dl.progress(move |event| {
        if matches!(event, Progress::Chunk { .. }) && !moved.exists() {
            std::fs::rename(&original, &moved).unwrap();
            std::fs::write(&original, b"mine").unwrap();
        }
    });
    assert!(dl.clone().execute().unwrap_err().is_transient());
    assert!(read_usable_resume(&path).is_none());
    assert!(matches!(
        dl.execute(),
        Err(DownloadError::DigestMismatch { .. })
    ));
    assert_eq!(std::fs::read(path).unwrap(), b"mine");
    assert_eq!(requests.lock().unwrap().len(), 1);
    if crate::xattr::resume_bytes(&File::open(&partial).unwrap()).is_ok() {
        assert_eq!(read_usable_resume(&partial).unwrap().downloaded, 3);
    }
}

#[test]
fn a_blob_needing_verification_cannot_be_sent_to_stdout() {
    let (base, requests) = crate::test_server::serve_with(vec![], Default::default());
    let result = OciDownload::new("org/repo@sha256:deadbeef")
        .api(format!("{base}/v2"))
        .output("-")
        .execute();
    assert!(
        matches!(result, Err(DownloadError::ChecksumOnStdout)),
        "{result:?}"
    );
    assert!(requests.lock().unwrap().is_empty());
}

#[test]
fn a_blob_that_fails_its_digest_is_removed() {
    let bytes = vec![5u8; 25_000];
    let digest = format!("sha256:{}", sha256_hex(b"something else"));
    let base = crate::test_server::serve(vec![(format!("/v2/org/repo/blobs/{digest}"), bytes)]);
    let dir = tempfile::tempdir().unwrap();

    let err = OciDownload::new(format!("org/repo@{digest}").as_str())
        .api(format!("{base}/v2"))
        .output(dir.path().to_string_lossy())
        .overwrite(OverwriteMode::Force)
        .execute()
        .unwrap_err();
    assert!(
        matches!(err, DownloadError::DigestMismatch { .. }),
        "{err:?}"
    );
    assert!(!dir.path().join("repo").exists());
}

#[test]
fn a_missing_manifest_is_an_http_error() {
    let base = crate::test_server::serve(vec![]);
    let err = OciDownload::new("org/repo:tag")
        .api(format!("{base}/v2"))
        .fetch_manifest()
        .unwrap_err();
    assert!(
        matches!(
            err,
            DownloadError::HttpError {
                status: 404,
                ..
            }
        ),
        "{err:?}"
    );
}

#[test]
fn a_truncated_manifest_names_the_parse_error() {
    let base = crate::test_server::serve(vec![(
        "/v2/org/repo/manifests/tag".into(),
        br#"{"mediaType": "x", "layers": ["#.to_vec(),
    )]);
    let err = OciDownload::new("org/repo:tag")
        .api(format!("{base}/v2"))
        .fetch_manifest()
        .unwrap_err();
    match err {
        DownloadError::InvalidJson {
            reason, ..
        } => {
            assert!(reason.contains("EOF"), "{reason}")
        }
        other => panic!("expected InvalidJson, got {other:?}"),
    }
}

#[test]
fn registry_url_keeps_segments_whole() {
    assert_eq!(
        registry_url("https://ghcr.io/v2/", "org/repo", "manifests", "1.0"),
        "https://ghcr.io/v2/org/repo/manifests/1.0"
    );
    assert_eq!(
        registry_url(
            "https://ghcr.io/v2",
            "org/re po",
            "blobs",
            "sha256:ab/../x?y#z"
        ),
        "https://ghcr.io/v2/org/re%20po/blobs/sha256:ab%2F..%2Fx%3Fy%23z"
    );
}

#[test]
fn test_oci_reference_with_registry_port() {
    let reference = OciReference::from("localhost:5000/repo");
    assert_eq!(reference.registry, "localhost:5000");
    assert_eq!(reference.package, "repo");
    assert_eq!(reference.tag, "latest");

    let reference = OciReference::from("localhost:5000/org/repo:v1");
    assert_eq!(reference.registry, "localhost:5000");
    assert_eq!(reference.package, "org/repo");
    assert_eq!(reference.tag, "v1");

    let dl = OciDownload::new("registry.example.com/org/repo:v1");
    assert_eq!(dl.api, "https://registry.example.com/v2");
}

#[test]
fn safe_layer_path_keeps_plain_name_inside_output_dir() {
    let out = Path::new("/tmp/soar-out");
    let path = safe_layer_path(out, "tool.AppImage").unwrap();
    assert_eq!(path, out.join("tool.AppImage"));
}

#[test]
fn safe_layer_path_strips_traversal_and_absolute_titles() {
    let out = Path::new("/tmp/soar-out");
    // `..`, nested escapes, and absolute paths all collapse to the final
    // component joined under the output dir.
    assert_eq!(
        safe_layer_path(out, "../../etc/passwd").unwrap(),
        out.join("passwd")
    );
    assert_eq!(
        safe_layer_path(out, "/etc/cron.d/evil").unwrap(),
        out.join("evil")
    );
    assert_eq!(safe_layer_path(out, "a/b/c").unwrap(), out.join("c"));
}

#[test]
fn safe_layer_path_rejects_titles_without_a_final_component() {
    let out = Path::new("/tmp/soar-out");
    for bad in ["", "..", "foo/..", "/", "."] {
        assert!(
            matches!(
                safe_layer_path(out, bad),
                Err(DownloadError::UnsafeLayerPath { .. })
            ),
            "expected {bad:?} to be rejected"
        );
    }
}

#[test]
fn test_oci_reference_from_str_simple() {
    let reference = OciReference::from("org/repo:tag");
    assert_eq!(reference.registry, "ghcr.io");
    assert_eq!(reference.package, "org/repo");
    assert_eq!(reference.tag, "tag");
}

#[test]
fn test_oci_reference_from_str_with_prefix() {
    let reference = OciReference::from("ghcr.io/org/repo:latest");
    assert_eq!(reference.registry, "ghcr.io");
    assert_eq!(reference.package, "org/repo");
    assert_eq!(reference.tag, "latest");
}

#[test]
fn test_oci_reference_from_str_with_digest() {
    let reference = OciReference::from("org/repo@sha256:deadbeef1234567890");
    assert_eq!(reference.registry, "ghcr.io");
    assert_eq!(reference.package, "org/repo");
    assert_eq!(reference.tag, "sha256:deadbeef1234567890");
}

#[test]
fn test_oci_reference_from_str_no_tag() {
    let reference = OciReference::from("org/repo");
    assert_eq!(reference.registry, "ghcr.io");
    assert_eq!(reference.package, "org/repo");
    assert_eq!(reference.tag, "latest");
}

#[test]
fn test_oci_reference_from_str_nested_package() {
    let reference = OciReference::from("org/team/repo:v1.0");
    assert_eq!(reference.registry, "ghcr.io");
    assert_eq!(reference.package, "org/team/repo");
    assert_eq!(reference.tag, "v1.0");
}

#[test]
fn test_oci_reference_from_str_digest_with_prefix() {
    let reference = OciReference::from("ghcr.io/org/repo@sha256:abc123");
    assert_eq!(reference.registry, "ghcr.io");
    assert_eq!(reference.package, "org/repo");
    assert_eq!(reference.tag, "sha256:abc123");
}

#[test]
fn test_oci_download_parallel_clamped() {
    let dl = OciDownload::new("org/repo:tag").parallel(0);
    assert_eq!(dl.parallel, 1);

    let dl = OciDownload::new("org/repo:tag").parallel(100);
    assert_eq!(dl.parallel, 100);
}

#[test]
fn test_oci_manifest_deserialize() {
    let json = r#"{
            "mediaType": "application/vnd.oci.image.manifest.v1+json",
            "config": {
                "mediaType": "application/vnd.oci.image.config.v1+json",
                "digest": "sha256:config123",
                "size": 512
            },
            "layers": [
                {
                    "mediaType": "application/vnd.oci.image.layer.v1.tar",
                    "digest": "sha256:layer123",
                    "size": 1024,
                    "annotations": {
                        "org.opencontainers.image.title": "file.tar.gz"
                    }
                }
            ]
        }"#;

    let manifest: OciManifest = serde_json::from_str(json).unwrap();
    assert_eq!(
        manifest.media_type,
        "application/vnd.oci.image.manifest.v1+json"
    );
    assert_eq!(manifest.config.digest, "sha256:config123");
    assert_eq!(manifest.layers.len(), 1);
    assert_eq!(manifest.layers[0].title(), Some("file.tar.gz"));
}

#[test]
fn test_oci_layer_deserialize_without_annotations() {
    let json = r#"{
            "mediaType": "application/vnd.oci.image.layer.v1.tar",
            "digest": "sha256:abc",
            "size": 2048
        }"#;

    let layer: OciLayer = serde_json::from_str(json).unwrap();
    assert_eq!(layer.media_type, "application/vnd.oci.image.layer.v1.tar");
    assert_eq!(layer.digest, "sha256:abc");
    assert_eq!(layer.size, 2048);
    assert!(layer.annotations.is_empty());
}
