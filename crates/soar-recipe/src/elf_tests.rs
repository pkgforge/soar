use super::*;

#[test]
fn reads_this_test_binary() {
    let exe = std::env::current_exe().unwrap();
    let elf = read(&File::open(exe).unwrap())
        .unwrap()
        .expect("an ELF file");
    let expected = if cfg!(target_arch = "x86_64") {
        62
    } else if cfg!(target_arch = "aarch64") {
        183
    } else {
        243
    };
    assert_eq!(elf.machine, expected);
    if let Some(interp) = &elf.interp {
        if cfg!(target_env = "musl") {
            assert!(interp.contains("ld-musl"), "{interp}");
        } else {
            assert!(interp.contains("ld-linux"), "{interp}");
            assert!(elf.glibc.is_some());
        }
    }
}

#[test]
fn a_text_file_is_not_elf() {
    assert_eq!(read(&b"#!/bin/sh\necho hi\n"[..]).unwrap(), None);
}

#[test]
fn a_32_bit_file_is_refused() {
    let mut header = [0u8; 64];
    header[..4].copy_from_slice(&MAGIC);
    header[4] = 1;
    header[5] = DATA_LE;
    assert!(read(&header[..]).is_err());
}

#[test]
fn glibc_versions() {
    assert_eq!(glibc_version("GLIBC_2.34"), Some(vec![2, 34]));
    assert_eq!(glibc_version("GLIBC_2.2.5"), Some(vec![2, 2, 5]));
    assert_eq!(glibc_version("GLIBC_PRIVATE"), None);
    assert_eq!(glibc_version("GCC_3.0"), None);
}
