//! Reading the machine and named sections of an ELF file.
//!
//! An AppImage is an ELF, and the one section soar cares about is `.upd_info`,
//! which names where updates come from. Sections are read only from 64-bit
//! little-endian files, which is every AppImage soar installs; anything else
//! reports no section rather than guessing at its layout. The machine is read
//! from any ELF program, since a program built for another machine is what it
//! finds.

use std::{
    fs::{File, OpenOptions},
    io::{Read, Seek, SeekFrom},
    os::unix::fs::OpenOptionsExt,
    path::Path,
};

use nix::fcntl::OFlag;

const ELF_MAGIC: [u8; 4] = [0x7f, b'E', b'L', b'F'];
const CLASS_64: u8 = 2;
const DATA_LE: u8 = 1;

const ET_EXEC: u16 = 2;
const ET_DYN: u16 = 3;
const EM_386: u16 = 3;
const EM_S390: u16 = 22;
const EM_PPC: u16 = 20;
const EM_PPC64: u16 = 21;
const EM_ARM: u16 = 40;
const EM_X86_64: u16 = 62;
const EM_AARCH64: u16 = 183;
const EM_RISCV: u16 = 243;
const EM_LOONGARCH: u16 = 258;

/// The CPUs that Linux runs on. Any other machine, such as a GPU, a
/// microcontroller or BPF, is code that a package can carry for a device.
/// Machine 6 is left out, since it names both the legacy i486 and the Intel
/// MCU.
const CPU_MACHINES: [u16; 17] = [
    EM_386,
    EM_S390,
    EM_PPC,
    EM_PPC64,
    EM_ARM,
    EM_X86_64,
    EM_AARCH64,
    EM_RISCV,
    EM_LOONGARCH,
    // SPARC, m68k, MIPS, PA-RISC, SPARC V9, SuperH, IA-64 and Alpha, which
    // no host in `arch_runs` runs.
    2,
    4,
    8,
    15,
    43,
    42,
    50,
    0x9026,
];

/// The `e_machine` of the ELF program or shared library at `path`.
///
/// Returns `None` for a file that is not an ELF file, for another kind of
/// ELF file such as an object file, for one built for a machine that is not
/// the CPU of a system soar knows, and for one that cannot be read. Those
/// say nothing of where the package runs.
pub fn program_machine(path: impl AsRef<Path>) -> Option<u16> {
    let mut head = [0u8; 20];
    // Not blocking, so a path that became a pipe cannot stall the read.
    let mut file = OpenOptions::new()
        .read(true)
        .custom_flags(OFlag::O_NONBLOCK.bits())
        .open(path)
        .ok()?;
    // A kernel stream, such as tracefs's `trace_pipe`, looks like an empty
    // regular file and blocks a read.
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() < head.len() as u64 {
        return None;
    }
    file.read_exact(&mut head).ok()?;
    if head[..4] != ELF_MAGIC {
        return None;
    }
    let read = |at: usize| {
        let bytes = [head[at], head[at + 1]];
        match head[5] {
            DATA_LE => Some(u16::from_le_bytes(bytes)),
            2 => Some(u16::from_be_bytes(bytes)),
            _ => None,
        }
    };
    let is_program = matches!(read(16)?, ET_EXEC | ET_DYN);
    read(18).filter(|machine| is_program && CPU_MACHINES.contains(machine))
}

/// Whether this system runs ELF files built for `machine` without an
/// emulator. A system of an architecture soar does not know runs everything,
/// so nothing is refused on a guess.
pub fn host_runs(machine: u16) -> bool {
    arch_runs(std::env::consts::ARCH, machine)
}

/// Whether a system of the Rust architecture `arch` runs ELF files built for
/// `machine`. A 64-bit x86, Arm or PowerPC system also runs 32-bit programs
/// of its family.
fn arch_runs(arch: &str, machine: u16) -> bool {
    let runs: &[u16] = match arch {
        "x86_64" => &[EM_X86_64, EM_386],
        "x86" => &[EM_386],
        "aarch64" => &[EM_AARCH64, EM_ARM],
        "arm" => &[EM_ARM],
        "riscv64" => &[EM_RISCV],
        "loongarch64" => &[EM_LOONGARCH],
        "powerpc64" => &[EM_PPC64, EM_PPC],
        "s390x" => &[EM_S390],
        _ => return true,
    };
    runs.contains(&machine)
}

/// The name of `machine` for messages, such as `aarch64`.
pub fn machine_name(machine: u16) -> String {
    let name = match machine {
        EM_386 => "i386",
        EM_X86_64 => "x86_64",
        EM_ARM => "arm",
        EM_AARCH64 => "aarch64",
        EM_RISCV => "riscv",
        EM_LOONGARCH => "loongarch",
        8 => "mips",
        EM_PPC => "powerpc",
        EM_PPC64 => "powerpc64",
        EM_S390 => "s390",
        _ => return format!("ELF machine {machine}"),
    };
    name.to_owned()
}

/// The contents of the named section, with trailing NUL padding removed.
///
/// Returns `None` when the file is not a 64-bit little-endian ELF, has no such
/// section, or cannot be read.
pub fn section_data(path: impl AsRef<Path>, name: &str) -> Option<Vec<u8>> {
    let mut file = File::open(path).ok()?;

    let mut ident = [0u8; 16];
    file.read_exact(&mut ident).ok()?;
    if ident[..4] != ELF_MAGIC || ident[4] != CLASS_64 || ident[5] != DATA_LE {
        return None;
    }

    // Section header table offset, entry size, count, and which entry holds
    // the section names.
    let shoff = read_u64(&mut file, 0x28)?;
    let shentsize = read_u16(&mut file, 0x3A)? as u64;
    let shnum = read_u16(&mut file, 0x3C)? as u64;
    let shstrndx = read_u16(&mut file, 0x3E)? as u64;
    if shoff == 0 || shnum == 0 || shstrndx >= shnum || shentsize < SECTION_HEADER_SIZE {
        return None;
    }

    let names = {
        let entry = shoff.checked_add(shstrndx.checked_mul(shentsize)?)?;
        let offset = read_u64(&mut file, entry.checked_add(0x18)?)?;
        let size = read_u64(&mut file, entry.checked_add(0x20)?)?;
        read_at(&mut file, offset, size)?
    };

    for i in 0..shnum {
        let entry = shoff.checked_add(i.checked_mul(shentsize)?)?;
        let name_offset = read_u32(&mut file, entry)? as usize;
        if !names_section(&names, name_offset, name) {
            continue;
        }
        let offset = read_u64(&mut file, entry.checked_add(0x18)?)?;
        let size = read_u64(&mut file, entry.checked_add(0x20)?)?;
        let mut data = read_at(&mut file, offset, size)?;
        while data.last() == Some(&0) {
            data.pop();
        }
        return Some(data);
    }
    None
}

/// Whether the NUL-terminated name at `offset` in the section name table is
/// `name`. It reads no further than that, since a file can hold many sections
/// that all name one long string.
fn names_section(names: &[u8], offset: usize, name: &str) -> bool {
    names
        .get(offset..)
        .and_then(|rest| rest.strip_prefix(name.as_bytes()))
        .is_some_and(|rest| rest.first().is_none_or(|b| *b == 0))
}

/// The size of a section header in a 64-bit file. A smaller one would let a
/// small file claim many sections.
const SECTION_HEADER_SIZE: u64 = 64;

/// Guards against a section header claiming a size no file could hold.
const MAX_SECTION: u64 = 1 << 20;

fn read_at(file: &mut File, offset: u64, size: u64) -> Option<Vec<u8>> {
    if size > MAX_SECTION {
        return None;
    }
    file.seek(SeekFrom::Start(offset)).ok()?;
    let mut buf = vec![0u8; size as usize];
    file.read_exact(&mut buf).ok()?;
    Some(buf)
}

fn read_u16(file: &mut File, offset: u64) -> Option<u16> {
    let b = read_at(file, offset, 2)?;
    Some(u16::from_le_bytes([b[0], b[1]]))
}

fn read_u32(file: &mut File, offset: u64) -> Option<u32> {
    let b = read_at(file, offset, 4)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn read_u64(file: &mut File, offset: u64) -> Option<u64> {
    let b = read_at(file, offset, 8)?;
    Some(u64::from_le_bytes([
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7],
    ]))
}

#[cfg(test)]
#[path = "elf_tests.rs"]
mod tests;
