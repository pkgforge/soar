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
