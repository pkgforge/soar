use super::*;

fn elf(machine: u16, interp: Option<&str>, glibc: Option<Vec<u32>>) -> Elf {
    Elf {
        machine,
        interp: interp.map(str::to_owned),
        needed: Vec::new(),
        glibc,
    }
}

#[test]
fn classifies_elf_files() {
    let x86 = Arch::X86_64;
    assert_eq!(elf_abi(&elf(62, None, None), x86), Ok(Abi::Static));
    assert_eq!(
        elf_abi(&elf(62, Some("/lib/ld-musl-x86_64.so.1"), None), x86),
        Ok(Abi::Musl)
    );
    assert_eq!(
        elf_abi(
            &elf(62, Some("/lib64/ld-linux-x86-64.so.2"), Some(vec![2, 34])),
            x86
        ),
        Ok(Abi::Glibc {
            min: "2.34".to_owned()
        })
    );
    assert_eq!(
        elf_abi(&elf(62, Some("/lib64/ld-linux-x86-64.so.2"), None), x86),
        Ok(Abi::Glibc {
            min: "2.2.5".to_owned()
        })
    );
    assert!(elf_abi(&elf(183, None, None), x86).is_err());
    assert!(elf_abi(&elf(62, Some("/system/bin/linker64"), None), x86).is_err());
}

#[test]
fn combines_abis() {
    let glibc = |v: &str| {
        Abi::Glibc {
            min: v.to_owned(),
        }
    };
    assert_eq!(combine(Abi::Static, Abi::Musl), Abi::Musl);
    assert_eq!(combine(Abi::Musl, glibc("2.17")), glibc("2.17"));
    assert_eq!(combine(glibc("2.9"), glibc("2.17")), glibc("2.17"));
    assert_eq!(combine(glibc("2.34"), glibc("2.17")), glibc("2.34"));
    assert_eq!(combine(Abi::Bundled, glibc("2.34")), Abi::Bundled);
}

#[test]
fn detects_packing() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("script");
    fs::write(&script, "#!/bin/sh\n").unwrap();
    assert_eq!(packing_of(&script), Ok(Packing::Plain));
    let run = |args: &[&str]| {
        let status = std::process::Command::new(args[0])
            .args(&args[1..])
            .current_dir(dir.path())
            .status()
            .unwrap();
        assert!(status.success(), "{args:?}");
    };
    run(&["tar", "-czf", "a.tar.gz", "script"]);
    assert_eq!(
        packing_of(&dir.path().join("a.tar.gz")),
        Ok(Packing::Archive)
    );
    run(&["gzip", "-k", "script"]);
    assert_eq!(
        packing_of(&dir.path().join("script.gz")),
        Ok(Packing::Compressed)
    );
    assert_eq!(
        packing_of(&std::env::current_exe().unwrap()),
        Ok(Packing::Plain)
    );
    let junk = dir.path().join("junk");
    fs::write(&junk, "hello").unwrap();
    assert!(packing_of(&junk).is_err());
}

#[test]
fn finds_every_magic() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("blob");
    let mut bytes = vec![0u8; (1 << 20) - 3];
    bytes.extend_from_slice(b"DWARFS\x02");
    bytes.extend_from_slice(&[0u8; 100]);
    bytes.extend_from_slice(b"DWARFS\x02");
    bytes[10..17].copy_from_slice(b"DWARFS\x02");
    fs::write(&path, &bytes).unwrap();
    let first = (1u64 << 20) - 3;
    assert_eq!(
        find_all(&path, DWARFS_MAGIC, 0),
        Ok(vec![10, first, first + 107])
    );
    assert_eq!(
        find_all(&path, DWARFS_MAGIC, 11),
        Ok(vec![first, first + 107])
    );
}

fn host_arch() -> Arch {
    if cfg!(target_arch = "x86_64") {
        Arch::X86_64
    } else if cfg!(target_arch = "aarch64") {
        Arch::Aarch64
    } else {
        Arch::Riscv64
    }
}

/// Packs `files`, as paths and contents, into a tarball in `dir`.
fn tarball(dir: &Path, files: &[(&str, Vec<u8>)]) -> PathBuf {
    let tree = dir.join("tree");
    for (path, bytes) in files {
        let at = tree.join(path);
        fs::create_dir_all(at.parent().unwrap()).unwrap();
        fs::write(at, bytes).unwrap();
    }
    pack(dir)
}

/// Packs the tree under `dir/tree` into a tarball in `dir`.
fn pack(dir: &Path) -> PathBuf {
    let tree = dir.join("tree");
    let out = dir.join("a.tar.gz");
    let status = std::process::Command::new("tar")
        .arg("-czf")
        .arg(&out)
        .arg("-C")
        .arg(&tree)
        .arg(".")
        .status()
        .unwrap();
    assert!(status.success());
    out
}

fn installing(paths: &[&str]) -> Artifact {
    Artifact {
        arch: host_arch(),
        url: None,
        asset: Some("a.tar.gz".to_owned()),
        root: String::new(),
        install: paths
            .iter()
            .map(|p| ((*p).to_owned(), (*p).to_owned()))
            .collect(),
        install_as: None,
        links: Default::default(),
        depends: Default::default(),
        extras: Default::default(),
        format: None,
        abi: None,
        blake3: None,
        sha256: None,
        size: None,
    }
}

#[test]
fn a_loader_left_out_of_the_install_bundles_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let exe = fs::read(std::env::current_exe().unwrap()).unwrap();
    let archive = tarball(
        dir.path(),
        &[
            ("bin/tool", exe.clone()),
            ("extras/ld-linux-x86-64.so.2", exe),
        ],
    );
    let scratch = dir.path().join("scratch");

    let measured = measure(&archive, &installing(&["bin/tool"]), &scratch).unwrap();
    assert_ne!(measured.abi, Abi::Bundled);

    let scratch = dir.path().join("again");
    let measured = measure(&archive, &installing(&["bin", "extras"]), &scratch).unwrap();
    assert_eq!(measured.abi, Abi::Bundled);
}

#[test]
fn a_bundle_still_needs_the_right_machine() {
    let dir = tempfile::tempdir().unwrap();
    let exe = fs::read(std::env::current_exe().unwrap()).unwrap();
    let mut foreign = exe.clone();
    let other: u16 = if cfg!(target_arch = "aarch64") {
        62
    } else {
        183
    };
    foreign[18..20].copy_from_slice(&other.to_le_bytes());
    let archive = tarball(
        dir.path(),
        &[("bin/tool", foreign), ("lib/ld-linux-x86-64.so.2", exe)],
    );

    let error = measure(
        &archive,
        &installing(&["bin", "lib"]),
        &dir.path().join("scratch"),
    )
    .unwrap_err();
    assert!(error.contains("bin/tool"), "{error}");
}

#[test]
fn a_onelf_or_appimage_installs_whole() {
    let artifact = installing(&["bin/tool"]);
    assert!(installs_whole(&artifact, "a onelf").is_err());
    assert!(installs_whole(&installing(&[]), "a onelf").is_ok());
}

/// Returns this test program with a onelf footer, which makes it read as
/// a onelf bundle.
fn onelf() -> Vec<u8> {
    let mut onelf = fs::read(std::env::current_exe().unwrap()).unwrap();
    let mut footer = [0u8; ONELF_FOOTER_SIZE];
    footer[..8].copy_from_slice(&ONELF_MAGIC);
    footer[68..76].copy_from_slice(&ONELF_END_MAGIC);
    onelf.extend_from_slice(&footer);
    onelf
}

#[test]
fn a_bundle_does_not_serve_the_programs_beside_it() {
    let dir = tempfile::tempdir().unwrap();
    let exe = fs::read(std::env::current_exe().unwrap()).unwrap();
    let archive = tarball(dir.path(), &[("tool", onelf()), ("helper", exe)]);

    let measured = measure(
        &archive,
        &installing(&["tool", "helper"]),
        &dir.path().join("scratch"),
    )
    .unwrap();
    let helper = file_abi(&std::env::current_exe().unwrap(), host_arch()).unwrap();
    let expected = if helper == Abi::Static {
        Abi::Bundled
    } else {
        helper
    };
    assert_eq!(measured.format, Format::Onelf);
    assert_eq!(measured.abi, expected);
}

#[test]
fn an_archive_is_measured_by_what_it_installs() {
    let dir = tempfile::tempdir().unwrap();
    let archive = tarball(
        dir.path(),
        &[("tool", onelf()), ("LICENSE", b"text".to_vec())],
    );

    let measured = measure(
        &archive,
        &installing(&["tool", "LICENSE"]),
        &dir.path().join("scratch"),
    )
    .unwrap();
    assert_eq!(
        measured,
        Measured {
            format: Format::Onelf,
            abi: Abi::Bundled,
        }
    );
}

#[test]
fn sources_the_installer_cannot_take_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let exe = fs::read(std::env::current_exe().unwrap()).unwrap();
    tarball(dir.path(), &[("real/bin/tool", exe)]);
    let tree = dir.path().join("tree");
    std::os::unix::fs::symlink("real", tree.join("alias")).unwrap();
    std::os::unix::fs::symlink("bin/tool", tree.join("real/link")).unwrap();
    let archive = pack(dir.path());

    for (sources, expected) in [
        (&["real/bin", "real/bin/tool"][..], "inside"),
        (&["alias/bin/tool"][..], "symbolic link"),
        (&["real/link"][..], "symbolic link"),
    ] {
        let scratch = tempfile::tempdir().unwrap();
        let error = measure(&archive, &installing(sources), scratch.path()).unwrap_err();
        assert!(error.contains(expected), "{sources:?}: {error}");
    }
}

#[test]
fn a_loader_is_an_elf_file() {
    let dir = tempfile::tempdir().unwrap();
    let exe = fs::read(std::env::current_exe().unwrap()).unwrap();
    let archive = tarball(
        dir.path(),
        &[
            ("bin/tool", exe),
            ("share/ld-linux-notes", b"text".to_vec()),
        ],
    );

    let measured = measure(
        &archive,
        &installing(&["bin", "share"]),
        &dir.path().join("scratch"),
    )
    .unwrap();
    assert_ne!(measured.abi, Abi::Bundled);
}

#[test]
fn read_only_directories_can_be_removed() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    tarball(dir.path(), &[("share/zsh/_tool", b"text".to_vec())]);
    let shared = dir.path().join("tree/share");
    fs::set_permissions(&shared, fs::Permissions::from_mode(0o555)).unwrap();
    let archive = pack(dir.path());
    fs::set_permissions(&shared, fs::Permissions::from_mode(0o755)).unwrap();

    let scratch = dir.path().join("scratch");
    extract(&archive, &scratch).unwrap();
    fs::remove_dir_all(&scratch).unwrap();
}
