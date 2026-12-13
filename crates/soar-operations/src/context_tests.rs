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
