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

/// The first bytes of an ELF file of `class`, `data` and `kind` built for
/// `machine`.
fn elf_header(class: u8, data: u8, kind: u16, machine: u16) -> Vec<u8> {
    let bytes = |value: u16| {
        if data == 2 {
            value.to_be_bytes()
        } else {
            value.to_le_bytes()
        }
    };
    let mut head = vec![0x7f, b'E', b'L', b'F', class, data, 1];
    head.resize(16, 0);
    head.extend(bytes(kind));
    head.extend(bytes(machine));
    head
}

/// The first bytes of an executable of `class` and `data` built for
/// `machine`.
fn header(class: u8, data: u8, machine: u16) -> Vec<u8> {
    elf_header(class, data, ET_EXEC, machine)
}

#[test]
fn reads_the_machine_of_any_class_and_byte_order() {
    for (class, data) in [(2, 1), (1, 1), (2, 2)] {
        let (_dir, path) = write(&header(class, data, EM_AARCH64));
        assert_eq!(
            program_machine(&path),
            Some(EM_AARCH64),
            "class {class} data {data}"
        );
    }
}

#[test]
fn a_script_or_a_short_file_has_no_machine() {
    let (_dir, script) = write(b"#!/bin/sh\necho hi\n");
    assert_eq!(program_machine(&script), None);
    let (_dir, short) = write(&header(2, 1, EM_X86_64)[..19]);
    assert_eq!(program_machine(&short), None);
    let (_dir, none) = write(&header(2, 1, 0));
    assert_eq!(program_machine(&none), None);
}

#[test]
fn code_for_a_device_has_no_machine() {
    // Intel MCU (or legacy i486), CUDA, AMD GPU, BPF and AVR.
    for device in [6, 190, 224, 247, 83] {
        let (_dir, code) = write(&elf_header(2, 1, ET_DYN, device));
        assert_eq!(program_machine(&code), None, "machine {device}");
    }
}

#[test]
fn a_shared_library_counts_and_an_object_file_does_not() {
    let (_dir, library) = write(&elf_header(2, 1, ET_DYN, EM_AARCH64));
    assert_eq!(program_machine(&library), Some(EM_AARCH64));
    let (_dir, object) = write(&elf_header(2, 1, 1, EM_AARCH64));
    assert_eq!(program_machine(&object), None);
}

#[test]
fn a_system_runs_its_own_machine_and_the_32_bit_one_of_its_family() {
    assert!(arch_runs("x86_64", EM_X86_64));
    assert!(arch_runs("x86_64", EM_386));
    assert!(!arch_runs("x86_64", EM_AARCH64));
    assert!(arch_runs("aarch64", EM_ARM));
    assert!(!arch_runs("aarch64", EM_X86_64));
    assert!(!arch_runs("riscv64", EM_X86_64));
    assert!(arch_runs("powerpc64", EM_PPC));
}

#[test]
fn a_system_of_an_unknown_architecture_runs_everything() {
    assert!(arch_runs("sparc64", EM_X86_64));
}

#[test]
fn a_pipe_is_not_waited_on() {
    let dir = tempfile::tempdir().unwrap();
    let pipe = dir.path().join("pipe");
    let made = std::process::Command::new("mkfifo")
        .arg(&pipe)
        .status()
        .unwrap();
    assert!(made.success());

    let (sender, receiver) = std::sync::mpsc::channel();
    // Opening a pipe would block the thread, so it runs on one of its own.
    std::thread::spawn(move || sender.send(program_machine(&pipe)));

    let machine = receiver
        .recv_timeout(std::time::Duration::from_secs(30))
        .expect("reading the machine waited on the pipe");
    assert_eq!(machine, None);
}

#[test]
fn a_program_for_a_cpu_no_host_runs_counts() {
    let (_dir, mips) = write(&header(1, 2, 8));

    assert_eq!(program_machine(&mips), Some(8));
    assert!(!arch_runs("x86_64", 8));
}

#[test]
fn a_section_table_at_the_end_of_the_address_space_holds_nothing() {
    let mut elf = elf_with_section(".upd_info", b"x");
    elf[0x28..0x30].copy_from_slice(&(u64::MAX - 8).to_le_bytes());
    let (_dir, path) = write(&elf);
    assert_eq!(section_data(&path, ".upd_info"), None);
}

#[test]
fn a_section_whose_name_only_starts_like_the_wanted_one_is_skipped() {
    let (_dir, path) = write(&elf_with_section(".upd_info_old", b"x"));
    assert_eq!(section_data(&path, ".upd_info"), None);
}

#[test]
fn section_headers_smaller_than_the_format_allows_are_refused() {
    let mut elf = elf_with_section(".upd_info", b"x");
    elf[0x3A..0x3C].copy_from_slice(&0u16.to_le_bytes());
    elf[0x3C..0x3E].copy_from_slice(&u16::MAX.to_le_bytes());
    let (_dir, path) = write(&elf);
    assert_eq!(section_data(&path, ".upd_info"), None);
}
