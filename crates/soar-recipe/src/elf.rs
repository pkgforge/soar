//! Reads what decides where an ELF file runs: its machine, its program
//! interpreter, the libraries it needs and the glibc symbol versions it
//! asks for.

use std::{fs::File, io, os::unix::fs::FileExt};

const MAGIC: [u8; 4] = [0x7f, b'E', b'L', b'F'];
const CLASS_64: u8 = 2;
const DATA_LE: u8 = 1;
const PT_LOAD: u32 = 1;
const PT_DYNAMIC: u32 = 2;
const PT_INTERP: u32 = 3;
const DT_NULL: u64 = 0;
const DT_NEEDED: u64 = 1;
const DT_STRTAB: u64 = 5;
const DT_STRSZ: u64 = 10;
const DT_VERNEED: u64 = 0x6fff_fffe;
const DT_VERNEEDNUM: u64 = 0x6fff_ffff;
const MAX_ENTRIES: usize = 4096;
const MALFORMED: &str = "an offset lies outside the file";
const MAX_STRING: usize = 4096;

/// Bytes that can be read at any offset, such as a file on disk or a file
/// read into memory.
pub(crate) trait ReadAt {
    /// Fills `buf` with the bytes at `offset`, or fails when there are not
    /// enough of them.
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()>;
}

impl ReadAt for File {
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        self.read_exact_at(buf, offset)
    }
}

impl ReadAt for [u8] {
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        let start = usize::try_from(offset).map_err(|_| io::ErrorKind::UnexpectedEof)?;
        let bytes = start
            .checked_add(buf.len())
            .and_then(|end| self.get(start..end))
            .ok_or(io::ErrorKind::UnexpectedEof)?;
        buf.copy_from_slice(bytes);
        Ok(())
    }
}

/// What an ELF file needs from the system that runs it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Elf {
    /// The `e_machine` of the header.
    pub machine: u16,
    /// The program interpreter, for a dynamically linked executable.
    pub interp: Option<String>,
    /// The libraries in `DT_NEEDED`.
    pub needed: Vec<String>,
    /// The newest `GLIBC_` symbol version it needs, as numbers.
    pub glibc: Option<Vec<u32>>,
}

/// Returns whether `head`, the first bytes of a file, start an ELF file.
pub(crate) fn is_elf(head: &[u8]) -> bool {
    head.starts_with(&MAGIC)
}

/// Returns whether `head`, the first bytes of a file, start a 32-bit ELF
/// file, which soar never installs as a program of its own.
pub(crate) fn is_elf32(head: &[u8]) -> bool {
    is_elf(head) && head.get(4) == Some(&1)
}

/// Reads the ELF file `src`, or returns `None` when it is not one.
///
/// Only 64-bit little-endian files are read, since those are all that soar
/// installs, and any other ELF file is an error.
pub(crate) fn read(src: &(impl ReadAt + ?Sized)) -> Result<Option<Elf>, String> {
    let mut magic = [0u8; 4];
    if src.read_at(0, &mut magic).is_err() || !is_elf(&magic) {
        return Ok(None);
    }
    let mut header = [0u8; 64];
    src.read_at(0, &mut header)
        .map_err(|_| "the ELF header is cut short".to_owned())?;
    if header[4] != CLASS_64 || header[5] != DATA_LE {
        return Err("only 64-bit little-endian ELF files are supported".to_owned());
    }
    let machine = u16_at(&header, 18);
    let phoff = u64_at(&header, 32);
    let phentsize = u64::from(u16_at(&header, 54));
    let phnum = usize::from(u16_at(&header, 56));
    // An object file has no program headers, and so no size for them.
    if phnum != 0 && phentsize < 56 {
        return Err("the program headers are malformed".to_owned());
    }

    let mut loads = Vec::new();
    let mut interp = None;
    let mut dynamic = None;
    for i in 0..phnum as u64 {
        let mut ph = [0u8; 56];
        let at = i
            .checked_mul(phentsize)
            .and_then(|o| o.checked_add(phoff))
            .ok_or(MALFORMED)?;
        src.read_at(at, &mut ph)
            .map_err(|e| format!("reading program header {i}: {e}"))?;
        let (offset, vaddr, filesz) = (u64_at(&ph, 8), u64_at(&ph, 16), u64_at(&ph, 32));
        match u32_at(&ph, 0) {
            PT_LOAD => loads.push((vaddr, offset, filesz)),
            PT_INTERP => interp = Some(string_at(src, offset, filesz)?),
            PT_DYNAMIC => dynamic = Some((offset, filesz)),
            _ => {}
        }
    }

    let mut elf = Elf {
        machine,
        interp,
        needed: Vec::new(),
        glibc: None,
    };
    if let Some((offset, size)) = dynamic {
        read_dynamic(src, &loads, offset, size, &mut elf)?;
    }
    Ok(Some(elf))
}

fn read_dynamic(
    src: &(impl ReadAt + ?Sized),
    loads: &[(u64, u64, u64)],
    offset: u64,
    size: u64,
    elf: &mut Elf,
) -> Result<(), String> {
    let mut needed = Vec::new();
    let (mut strtab, mut strsz, mut verneed, mut verneednum) = (None, 0, None, 0);
    let mut ended = false;
    for i in 0..(size / 16).min(MAX_ENTRIES as u64) {
        let mut entry = [0u8; 16];
        src.read_at(add(offset, i * 16)?, &mut entry)
            .map_err(|e| format!("reading the dynamic section: {e}"))?;
        let (tag, value) = (u64_at(&entry, 0), u64_at(&entry, 8));
        match tag {
            DT_NULL => {
                ended = true;
                break;
            }
            DT_NEEDED => needed.push(value),
            DT_STRTAB => strtab = Some(value),
            DT_STRSZ => strsz = value,
            DT_VERNEED => verneed = Some(value),
            DT_VERNEEDNUM => verneednum = value,
            _ => {}
        }
    }
    if !ended && size / 16 > MAX_ENTRIES as u64 {
        return Err("the dynamic section is longer than any real program's".to_owned());
    }
    if verneednum > MAX_ENTRIES as u64 {
        return Err("it needs more symbol versions than any real program".to_owned());
    }
    let Some(strtab) = strtab.map(|a| file_offset(loads, a)).transpose()?.flatten() else {
        return Ok(());
    };
    let name = |at: u64| {
        if at >= strsz {
            return Err("a name lies outside the string table".to_owned());
        }
        string_at(src, add(strtab, at)?, strsz - at)
    };
    for at in needed {
        elf.needed.push(name(at)?);
    }

    let Some(mut need) = verneed
        .map(|a| file_offset(loads, a))
        .transpose()?
        .flatten()
    else {
        return Ok(());
    };
    let mut budget = MAX_ENTRIES;
    for _ in 0..verneednum {
        let mut vn = [0u8; 16];
        src.read_at(need, &mut vn)
            .map_err(|e| format!("reading the version needs: {e}"))?;
        let (count, mut aux) = (u16_at(&vn, 2), add(need, u64::from(u32_at(&vn, 8)))?);
        for _ in 0..count {
            budget = budget
                .checked_sub(1)
                .ok_or("it needs more symbol versions than any real program")?;
            let mut vna = [0u8; 16];
            src.read_at(aux, &mut vna)
                .map_err(|e| format!("reading the version needs: {e}"))?;
            if let Some(version) = glibc_version(&name(u64::from(u32_at(&vna, 8)))?)
                && elf.glibc.as_ref().is_none_or(|v| version > *v)
            {
                elf.glibc = Some(version);
            }
            match u32_at(&vna, 12) {
                0 => break,
                next => aux = add(aux, u64::from(next))?,
            }
        }
        match u32_at(&vn, 12) {
            0 => break,
            next => need = add(need, u64::from(next))?,
        }
    }
    Ok(())
}

/// Returns the numbers of a symbol version such as `GLIBC_2.34`.
pub(crate) fn glibc_version(name: &str) -> Option<Vec<u32>> {
    name.strip_prefix("GLIBC_")?
        .split('.')
        .map(|part| part.parse().ok())
        .collect()
}

/// Returns where the address `addr` is in the file, from the segments
/// `loads` map it from, or `None` when no segment maps it.
fn file_offset(loads: &[(u64, u64, u64)], addr: u64) -> Result<Option<u64>, String> {
    for &(vaddr, offset, filesz) in loads {
        let end = add(vaddr, filesz)?;
        if (vaddr..end).contains(&addr) {
            return add(addr - vaddr, offset).map(Some);
        }
    }
    Ok(None)
}

fn add(a: u64, b: u64) -> Result<u64, String> {
    a.checked_add(b).ok_or_else(|| MALFORMED.to_owned())
}

/// Reads the NUL-terminated string at `offset`, which must end within
/// `max` bytes and within `MAX_STRING`.
fn string_at(src: &(impl ReadAt + ?Sized), offset: u64, max: u64) -> Result<String, String> {
    let max = usize::try_from(max).unwrap_or(usize::MAX).min(MAX_STRING);
    let mut out = Vec::new();
    let mut chunk = [0u8; 64];
    while out.len() < max {
        let at = add(offset, out.len() as u64)?;
        let mut filled = chunk.len().min(max - out.len());
        while filled > 0 && src.read_at(at, &mut chunk[..filled]).is_err() {
            filled /= 2;
        }
        if filled == 0 {
            break;
        }
        if let Some(end) = chunk[..filled].iter().position(|&b| b == 0) {
            out.extend_from_slice(&chunk[..end]);
            return String::from_utf8(out).map_err(|_| "a name is not UTF-8".to_owned());
        }
        out.extend_from_slice(&chunk[..filled]);
    }
    Err("a name does not end within its bounds".to_owned())
}

fn u16_at(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().expect("four bytes"))
}

fn u64_at(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().expect("eight bytes"))
}

#[cfg(test)]
#[path = "elf_tests.rs"]
mod tests;
