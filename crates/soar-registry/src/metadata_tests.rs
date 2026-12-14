use super::*;

#[test]
fn remote_urls_are_not_local() {
    assert!(local_metadata_path("https://example.com/metadata.sdb.zstd", false).is_none());
    assert!(local_metadata_path("http://example.com/metadata.sdb.zstd", true).is_none());
    assert!(local_metadata_path("https://example.com/$SOAR_TEST_UNSET_VARIABLE", true).is_none());
}

#[test]
fn file_scheme_and_paths_are_local() {
    assert_eq!(
        local_metadata_path("file:///tmp/metadata.sdb.zstd", false)
            .unwrap()
            .unwrap(),
        PathBuf::from("/tmp/metadata.sdb.zstd")
    );
    assert_eq!(
        local_metadata_path("/srv/repo/metadata.sdb.zstd", false)
            .unwrap()
            .unwrap(),
        PathBuf::from("/srv/repo/metadata.sdb.zstd")
    );
}

#[test]
fn local_metadata_paths_look_up_variables_in_the_selected_mode() {
    for url in [
        "$SOAR_TEST_UNSET_VARIABLE/metadata.json",
        "file://${SOAR_TEST_UNSET_VARIABLE}/metadata.json",
    ] {
        for (mode, expected) in [
            (false, "SOAR_TEST_UNSET_VARIABLE"),
            (true, "SOAR_SYSTEM_TEST_UNSET_VARIABLE"),
        ] {
            let path = local_metadata_path(url, mode);
            assert!(matches!(
                path,
                Some(Err(soar_utils::error::PathError::MissingEnvVar { var, .. })) if var == expected
            ));
        }
    }
}

const PACKAGE: &str = r#"{"pkg_id":"a.org","pkg_name":"a","version":"1",
        "download_url":"https://example.com/a","description":"x"}"#;

fn names(packages: Vec<RemotePackage>) -> Vec<String> {
    packages.into_iter().map(|p| p.pkg_name).collect()
}

#[test]
fn both_index_shapes_parse() {
    let bare = format!("[{PACKAGE}]");
    let versioned = format!(r#"{{"format":1,"packages":[{PACKAGE}]}}"#);
    assert_eq!(names(parse_index(bare.as_bytes()).unwrap()), ["a"]);
    assert_eq!(names(parse_index(versioned.as_bytes()).unwrap()), ["a"]);
}

#[test]
fn a_newer_format_is_refused() {
    let index = format!(r#"{{"format":2,"packages":[{PACKAGE}]}}"#);
    assert!(matches!(
        parse_index(index.as_bytes()),
        Err(RegistryError::UnsupportedFormat {
            found: 2,
            ..
        })
    ));
}

#[test]
fn a_byte_order_mark_is_skipped() {
    for index in [
        format!("\u{feff}[{PACKAGE}]"),
        format!("\u{feff}{{\"format\":1,\"packages\":[{PACKAGE}]}}"),
    ] {
        assert_eq!(names(parse_index(index.as_bytes()).unwrap()), ["a"]);
        let reader = BufReader::new(index.as_bytes());
        assert_eq!(names(parse_index_reader(reader).unwrap()), ["a"]);
    }
}

#[test]
fn compressed_metadata_is_decoded_without_leaving_files() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("metadata.db");

    let json = format!("\u{feff}[{PACKAGE}]");
    let compressed = zstd::encode_all(json.as_bytes(), 0).unwrap();
    let MetadataContent::Json(packages) = process_metadata_content(compressed, &db_path).unwrap()
    else {
        panic!("expected JSON metadata");
    };
    assert_eq!(names(packages), ["a"]);

    let mut sqlite = SQLITE_MAGIC_BYTES.to_vec();
    sqlite.extend_from_slice(b"rest of the database");
    let compressed = zstd::encode_all(sqlite.as_slice(), 0).unwrap();
    let MetadataContent::SqliteDb(bytes) = process_metadata_content(compressed, &db_path).unwrap()
    else {
        panic!("expected a SQLite database");
    };
    assert_eq!(bytes, sqlite);

    let broken = zstd::encode_all(&b"[{\"pkg_name\":"[..], 0).unwrap();
    assert!(process_metadata_content(broken, &db_path).is_err());

    assert_eq!(
        fs::read_dir(dir.path()).unwrap().count(),
        0,
        "file left behind"
    );
}

#[test]
fn https_is_always_allowed() {
    assert!(ensure_remote_scheme_allowed("https://x/m.sdb", "https", false).is_ok());
    assert!(ensure_remote_scheme_allowed("https://x/m.sdb", "https", true).is_ok());
}

#[test]
fn http_requires_signature_verification() {
    assert!(ensure_remote_scheme_allowed("http://x/m.sdb", "http", true).is_ok());
    assert!(matches!(
        ensure_remote_scheme_allowed("http://x/m.sdb", "http", false),
        Err(RegistryError::InsecureUrl(_))
    ));
}

#[test]
fn unknown_schemes_are_rejected() {
    assert!(matches!(
        ensure_remote_scheme_allowed("ftp://x/m.sdb", "ftp", true),
        Err(RegistryError::InsecureUrl(_))
    ));
}
