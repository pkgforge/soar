use super::*;

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn replaced_metadata_keeps_the_old_mode_and_starts_like_a_created_file() {
    let dir = tempfile::tempdir().unwrap();
    let created = dir.path().join("created");
    File::create(&created).unwrap();
    let db = dir.path().join("metadata.db");

    replace_metadata_db(MetadataContent::Json(Vec::new()), &db, "repo").unwrap();
    assert_eq!(mode(&db), mode(&created));

    fs::set_permissions(&db, fs::Permissions::from_mode(0o640)).unwrap();
    replace_metadata_db(MetadataContent::Json(Vec::new()), &db, "repo").unwrap();
    assert_eq!(mode(&db), 0o640);

    let left: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(left.len(), 2, "temporary files left behind: {left:?}");
}

#[test]
fn metadata_without_an_etag_is_told_apart_by_when_it_was_written() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("metadata.db");
    File::create(&db).unwrap();
    let written = |secs: u64| {
        File::options()
            .write(true)
            .open(&db)
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(secs))
            .unwrap();
        generation(Some(String::new()), &db)
    };

    let first = written(1);
    assert!(first.is_some());
    assert_ne!(first, written(2));
    assert_eq!(
        generation(Some("e1".to_owned()), &db).as_deref(),
        Some("e1")
    );
}

#[tokio::test]
async fn sync_uses_the_context_mode_for_local_metadata() {
    // Isolate both the process-wide repository cache and the test environment.
    const PROBE: &str = "SOAR_TEST_METADATA_PROBE";
    if let Some(entry) = std::env::var_os(PROBE) {
        assert!(!is_system_mode());
        let config = Config::new_for_mode(Path::new(&entry), true).unwrap();
        let ctx = SoarContext::new(config, Arc::new(soar_events::NullSink));
        ctx.sync().await.unwrap();
        return;
    }

    let root = tempfile::tempdir().unwrap();
    let entry = root.path().join("soar.stav");
    fs::write(
        &entry,
        r#"
repository soarpkgs {
  url = "file://${SOAR_ROOT}/index.json"
  verify_signatures = false
}
"#,
    )
    .unwrap();
    fs::write(
        root.path().join("index.json"),
        r#"{"format":1,"packages":[]}"#,
    )
    .unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "context::tests::sync_uses_the_context_mode_for_local_metadata",
        ])
        .env_clear()
        .env(PROBE, &entry)
        .env("HOME", root.path())
        .env("SOAR_ROOT", root.path().join("user"))
        .env("SOAR_SYSTEM_ROOT", root.path())
        .env("SOAR_REPOSITORIES", root.path().join("repos"))
        .status()
        .unwrap();
    assert!(status.success());
    assert!(root.path().join("repos/soarpkgs/metadata.db").is_file());
}
