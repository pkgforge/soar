use std::io::Write;

use tempfile::tempdir;

use super::*;

/// A minimal 64-bit little-endian ELF carrying two sections: the name
/// table and one named section holding `payload`.
fn elf_with_section(name: &str, payload: &[u8]) -> Vec<u8> {
    let shentsize: u64 = 64;
    let names = format!("\0{name}\0");
    let header_len: u64 = 64;
    let names_offset = header_len;
    let payload_offset = names_offset + names.len() as u64;
    let shoff = payload_offset + payload.len() as u64;

    let mut out = vec![0u8; header_len as usize];
    out[..4].copy_from_slice(&ELF_MAGIC);
    out[4] = CLASS_64;
    out[5] = DATA_LE;
    out[0x28..0x30].copy_from_slice(&shoff.to_le_bytes());
    out[0x3A..0x3C].copy_from_slice(&(shentsize as u16).to_le_bytes());
    out[0x3C..0x3E].copy_from_slice(&2u16.to_le_bytes());
    out[0x3E..0x40].copy_from_slice(&0u16.to_le_bytes());

    out.extend_from_slice(names.as_bytes());
    out.extend_from_slice(payload);

    let mut entry = |name_offset: u32, offset: u64, size: u64| {
        let mut e = vec![0u8; shentsize as usize];
        e[0..4].copy_from_slice(&name_offset.to_le_bytes());
        e[0x18..0x20].copy_from_slice(&offset.to_le_bytes());
        e[0x20..0x28].copy_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&e);
    };
    entry(0, names_offset, names.len() as u64);
    entry(1, payload_offset, payload.len() as u64);
    out
}

fn write(bytes: &[u8]) -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempdir().unwrap();
    let path = dir.path().join("app");
    File::create(&path).unwrap().write_all(bytes).unwrap();
    (dir, path)
}

#[test]
fn reads_a_named_section() {
    let (_dir, path) = write(&elf_with_section(
        ".upd_info",
        b"zsync|https://e.test/a.zsync",
    ));
    assert_eq!(
        section_data(&path, ".upd_info").as_deref(),
        Some(&b"zsync|https://e.test/a.zsync"[..])
    );
}

#[test]
fn strips_the_nul_padding_a_section_is_padded_with() {
    let (_dir, path) = write(&elf_with_section(".upd_info", b"zsync|u\0\0\0\0"));
    assert_eq!(
        section_data(&path, ".upd_info").as_deref(),
        Some(&b"zsync|u"[..])
    );
}

#[test]
fn absent_section_and_non_elf_report_nothing() {
    let (_dir, path) = write(&elf_with_section(".upd_info", b"x"));
    assert_eq!(section_data(&path, ".missing"), None);

    let (_dir, plain) = write(b"#!/bin/sh\necho hi\n");
    assert_eq!(section_data(&plain, ".upd_info"), None);
}
