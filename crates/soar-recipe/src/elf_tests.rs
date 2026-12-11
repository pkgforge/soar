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
    assert!(is_elf32(&header));
    assert!(read(&header[..]).is_err());
    header[4] = CLASS_64;
    assert!(!is_elf32(&header));
}

#[test]
fn glibc_versions() {
    assert_eq!(glibc_version("GLIBC_2.34"), Some(vec![2, 34]));
    assert_eq!(glibc_version("GLIBC_2.2.5"), Some(vec![2, 2, 5]));
    assert_eq!(glibc_version("GLIBC_PRIVATE"), None);
    assert_eq!(glibc_version("GCC_3.0"), None);
}

#[test]
fn reads_an_object_without_program_headers() {
    let mut header = [0u8; 64];
    header[..4].copy_from_slice(&MAGIC);
    header[4] = CLASS_64;
    header[5] = DATA_LE;
    header[18..20].copy_from_slice(&62u16.to_le_bytes());
    let elf = read(&header[..]).unwrap().unwrap();
    assert_eq!(elf.machine, 62);
    assert_eq!(elf.interp, None);
}

#[test]
fn a_cut_short_header_is_refused() {
    assert!(read(&MAGIC[..]).is_err());
}

#[test]
fn an_overflowing_segment_is_refused() {
    let loads = [(u64::MAX - 15, 0, 64)];
    assert!(file_offset(&loads, u64::MAX - 15).is_err());
    assert_eq!(file_offset(&[(0x1000, 0, 64)], 0x1010), Ok(Some(0x10)));
}

/// Returns an x86_64 ELF file that needs `GLIBC_2.2.5` once for each of
/// its `aux` version records, all of them in one chain.
fn needing_versions(aux: usize) -> Vec<u8> {
    let mut file = vec![0u8; 288 + aux * 16];
    let len = file.len() as u64;
    let put = |file: &mut [u8], at: usize, bytes: &[u8]| {
        file[at..at + bytes.len()].copy_from_slice(bytes);
    };
    put(&mut file, 0, &MAGIC);
    put(&mut file, 4, &[CLASS_64, DATA_LE]);
    put(&mut file, 18, &62u16.to_le_bytes());
    put(&mut file, 32, &64u64.to_le_bytes());
    put(&mut file, 54, &56u16.to_le_bytes());
    put(&mut file, 56, &2u16.to_le_bytes());
    for (i, (kind, offset, size)) in [(PT_LOAD, 0u64, len), (PT_DYNAMIC, 176, 80)]
        .into_iter()
        .enumerate()
    {
        let ph = 64 + i * 56;
        put(&mut file, ph, &kind.to_le_bytes());
        put(&mut file, ph + 8, &offset.to_le_bytes());
        put(&mut file, ph + 16, &offset.to_le_bytes());
        put(&mut file, ph + 32, &size.to_le_bytes());
    }
    let dynamic = [
        (DT_STRTAB, 256),
        (DT_STRSZ, 13),
        (DT_VERNEED, 272),
        (DT_VERNEEDNUM, 1),
        (DT_NULL, 0),
    ];
    for (i, (tag, value)) in dynamic.into_iter().enumerate() {
        put(&mut file, 176 + i * 16, &tag.to_le_bytes());
        put(&mut file, 176 + i * 16 + 8, &u64::to_le_bytes(value));
    }
    put(&mut file, 256, b"\0GLIBC_2.2.5\0");
    put(&mut file, 274, &(aux as u16).to_le_bytes());
    put(&mut file, 280, &16u32.to_le_bytes());
    for i in 0..aux {
        let at = 288 + i * 16;
        put(&mut file, at + 8, &1u32.to_le_bytes());
        let next: u32 = if i + 1 == aux { 0 } else { 16 };
        put(&mut file, at + 12, &next.to_le_bytes());
    }
    file
}

#[test]
fn reads_the_symbol_versions_a_file_needs() {
    let elf = read(needing_versions(3).as_slice()).unwrap().unwrap();
    assert_eq!(elf.glibc, Some(vec![2, 2, 5]));
}

#[test]
fn too_many_symbol_versions_are_refused() {
    assert!(read(needing_versions(MAX_ENTRIES).as_slice()).is_ok());
    let error = read(needing_versions(MAX_ENTRIES + 1).as_slice()).unwrap_err();
    assert!(error.contains("more symbol versions"), "{error}");
}

#[test]
fn a_string_ends_within_its_bounds() {
    assert_eq!(string_at(&b"abc\0zz"[..], 0, 4), Ok("abc".to_owned()));
    assert_eq!(string_at(&b"abcd\0"[..], 0, 5), Ok("abcd".to_owned()));
    assert!(string_at(&b"abcde\0"[..], 0, 4).is_err());
    assert!(string_at(&b"abc"[..], 0, 100).is_err());
}
