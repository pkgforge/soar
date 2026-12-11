//! Measures a downloaded artifact: how it is packed, and what it needs
//! from the host to run.

use std::{
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
};

use compak::ArchiveFormat;
use onelf_format::{
    END_MAGIC as ONELF_END_MAGIC, FOOTER_SIZE as ONELF_FOOTER_SIZE, MAGIC as ONELF_MAGIC,
};
use squishy::appimage::{AppImage, AppImageEntryKind};

use crate::{
    Abi, Arch, Artifact, Format,
    elf::{self, Elf},
};

const APPIMAGE_MAGIC: [u8; 3] = [b'A', b'I', 0x02];

/// What resolve measured of an artifact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Measured {
    /// What it installs.
    pub format: Format,
    /// What it needs from the host to run.
    pub abi: Abi,
}

/// Measures the artifact downloaded to `path`, which `artifact` describes.
///
/// An archive is extracted into `scratch`, and every `install` source must
/// be in it. Every ELF file that is installed must be built for the
/// artifact's architecture.
pub fn measure(path: &Path, artifact: &Artifact, scratch: &Path) -> Result<Measured, String> {
    let (format, abi) = match packing_of(path)? {
        Packing::Plain => (Format::Binary, single_abi(path, artifact)?),
        Packing::Compressed => {
            extract(path, scratch)?;
            let mut files = Vec::new();
            walk(scratch, &mut files)?;
            let [file] = files.as_slice() else {
                return Err("it decompresses to more than one file".to_owned());
            };
            (Format::Binary, single_abi(file, artifact)?)
        }
        Packing::Archive => return archive(path, artifact, scratch),
        Packing::Appimage => {
            installs_whole(artifact, "an AppImage")?;
            outer_machine(path, artifact.arch)?;
            (Format::Appimage, appimage_abi(path, artifact.arch)?)
        }
        Packing::Onelf => {
            installs_whole(artifact, "a onelf")?;
            outer_machine(path, artifact.arch)?;
            (Format::Onelf, Abi::Bundled)
        }
    };
    Ok(Measured {
        format,
        abi,
    })
}

/// How a downloaded file is packed, which decides how resolve reads it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Packing {
    /// One executable or script, as it is.
    Plain,
    /// One file compressed with gzip, xz, bzip2 or Zstandard.
    Compressed,
    /// An archive, such as a tarball or a zip file.
    Archive,
    /// An AppImage.
    Appimage,
    /// A onelf bundle.
    Onelf,
}

/// Returns how the file at `path` is packed, from its magic bytes.
pub(crate) fn packing_of(path: &Path) -> Result<Packing, String> {
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let mut head = [0u8; 512];
    let read = read_up_to(&mut file, &mut head)?;
    let head = &head[..read];
    if elf::is_elf(head) {
        if head.get(8..11) == Some(&APPIMAGE_MAGIC[..]) {
            return Ok(Packing::Appimage);
        }
        if is_onelf(&mut file)? {
            return Ok(Packing::Onelf);
        }
        return Ok(Packing::Plain);
    }
    if compak::format::detect_from_bytes(head).is_some() {
        return match compak::format::detect_from_file(path).map_err(|e| e.to_string())? {
            ArchiveFormat::Gz | ArchiveFormat::Xz | ArchiveFormat::Bz2 | ArchiveFormat::Zst => {
                Ok(Packing::Compressed)
            }
            _ => Ok(Packing::Archive),
        };
    }
    if head.starts_with(b"#!") {
        return Ok(Packing::Plain);
    }
    Err("it is not an ELF file, an archive or a script".to_owned())
}

fn is_onelf(file: &mut File) -> Result<bool, String> {
    let size = file.metadata().map_err(|e| e.to_string())?.len();
    if size < ONELF_FOOTER_SIZE as u64 {
        return Ok(false);
    }
    let mut footer = [0u8; ONELF_FOOTER_SIZE];
    file.seek(SeekFrom::Start(size - ONELF_FOOTER_SIZE as u64))
        .and_then(|_| file.read_exact(&mut footer))
        .map_err(|e| e.to_string())?;
    Ok(footer[..8] == ONELF_MAGIC && footer[68..76] == ONELF_END_MAGIC)
}

fn read_up_to(file: &mut File, buf: &mut [u8]) -> Result<usize, String> {
    let mut filled = 0;
    while filled < buf.len() {
        match file.read(&mut buf[filled..]).map_err(|e| e.to_string())? {
            0 => break,
            n => filled += n,
        }
    }
    Ok(filled)
}

/// Returns the `e_machine` that ELF files built for `arch` carry.
fn machine(arch: Arch) -> u16 {
    match arch {
        Arch::X86_64 => 62,
        Arch::Aarch64 => 183,
        Arch::Riscv64 => 243,
    }
}

/// Returns the oldest glibc that runs on `arch`, which a program that needs
/// no newer symbol version runs on.
fn glibc_baseline(arch: Arch) -> &'static str {
    match arch {
        Arch::X86_64 => "2.2.5",
        Arch::Aarch64 => "2.17",
        Arch::Riscv64 => "2.27",
    }
}

/// Fails unless `elf` is built for `arch`.
fn check_machine(elf: &Elf, arch: Arch) -> Result<(), String> {
    if elf.machine != machine(arch) {
        return Err(format!(
            "it is built for ELF machine {}, not {arch}",
            elf.machine
        ));
    }
    Ok(())
}

/// Returns what the ELF file `elf` needs to run on `arch`.
pub(crate) fn elf_abi(elf: &Elf, arch: Arch) -> Result<Abi, String> {
    check_machine(elf, arch)?;
    let glibc = || {
        Abi::Glibc {
            min: elf.glibc.as_ref().map_or_else(
                || glibc_baseline(arch).to_owned(),
                |v| v.iter().map(u32::to_string).collect::<Vec<_>>().join("."),
            ),
        }
    };
    match elf.interp.as_deref() {
        Some(interp) if interp.contains("ld-musl") => Ok(Abi::Musl),
        Some(interp) if interp.contains("ld-linux") => Ok(glibc()),
        Some(interp) => Err(format!("it needs the unknown interpreter `{interp}`")),
        None if elf.glibc.is_some() => Ok(glibc()),
        None if elf.needed.iter().any(|n| n.starts_with("libc.musl")) => Ok(Abi::Musl),
        None => Ok(Abi::Static),
    }
}

/// Returns the abi that a set of files with abis `a` and `b` needs: a
/// bundled loader serves everything, glibc needs its newest minimum, and
/// musl beats static.
pub(crate) fn combine(a: Abi, b: Abi) -> Abi {
    fn rank(abi: &Abi) -> u8 {
        match abi {
            Abi::Static => 0,
            Abi::Musl => 1,
            Abi::Glibc {
                ..
            } => 2,
            Abi::Bundled => 3,
        }
    }
    match (a, b) {
        (
            Abi::Glibc {
                min: x,
            },
            Abi::Glibc {
                min: y,
            },
        ) => {
            let key = |v: &str| elf::glibc_version(&format!("GLIBC_{v}")).unwrap_or_default();
            Abi::Glibc {
                min: if key(&y) > key(&x) { y } else { x },
            }
        }
        (a, b) => {
            if rank(&b) > rank(&a) {
                b
            } else {
                a
            }
        }
    }
}

/// Measures a single file that installs whole, which `install` cannot
/// pick paths out of.
fn single_abi(path: &Path, artifact: &Artifact) -> Result<Abi, String> {
    installs_whole(artifact, "a single file")?;
    file_abi(path, artifact.arch)
}

/// Fails when `artifact`, which is `what` and installs whole, has paths in
/// `install` that nothing would take out of it.
fn installs_whole(artifact: &Artifact, what: &str) -> Result<(), String> {
    if artifact.install.is_empty() {
        return Ok(());
    }
    Err(format!("{what} installs with `install_as`, not `install`"))
}

fn file_abi(path: &Path, arch: Arch) -> Result<Abi, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    match elf::read(&file)? {
        Some(elf) => elf_abi(&elf, arch),
        None => Ok(Abi::Static),
    }
}

fn outer_machine(path: &Path, arch: Arch) -> Result<(), String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let elf = elf::read(&file)?.ok_or("its runtime is not an ELF file")?;
    check_machine(&elf, arch)
}

/// Returns whether `name` is a dynamic loader that a bundle carries.
fn is_loader(name: &str) -> bool {
    name.starts_with("ld-linux") || name.starts_with("ld-musl")
}

/// The magic of a DwarFS image, with its major version.
const DWARFS_MAGIC: &[u8] = b"DWARFS\x02";

/// Measures an AppImage from its payload. A runtime may carry more than
/// one file system, such as a small SquashFS stub before a DwarFS image,
/// so every payload is read until one holds the application.
fn appimage_abi(path: &Path, arch: Arch) -> Result<Abi, String> {
    let path = path.to_path_buf();
    let base = squishy::appimage::get_offset(&path).map_err(|e| e.to_string())?;
    let mut offsets = vec![base];
    offsets.extend(find_all(&path, DWARFS_MAGIC, base)?);
    for offset in offsets {
        let Ok(mut image) = AppImage::new(None, &path, Some(offset)) else {
            continue;
        };
        if let Some(abi) = payload_abi(&mut image, arch)? {
            return Ok(abi);
        }
    }
    Err("found no ELF file in the AppImage".to_owned())
}

/// Returns what the files of `image` need, or `None` when it holds no ELF
/// file and no loader.
fn payload_abi(image: &mut AppImage<'_>, arch: Arch) -> Result<Option<Abi>, String> {
    let entries: Vec<_> = image.entries().collect();
    let loaders = entries.iter().filter(|entry| {
        entry.kind != AppImageEntryKind::Directory
            && entry
                .path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(is_loader)
    });
    // A loader is the one file of a bundle that has to run on the host, so
    // its machine stands for the payload's.
    let mut bundles_loader = false;
    for entry in loaders {
        if entry.kind != AppImageEntryKind::File {
            bundles_loader = true;
            continue;
        }
        // The runtime's machine is checked already, so a loader whose blocks
        // squishy cannot decode still marks a bundle, unchecked.
        let Ok(bytes) = image.read_entry(entry) else {
            bundles_loader = true;
            continue;
        };
        // Bundles that run 32-bit programs carry a 32-bit loader beside
        // their own, and the payload's machine is the 64-bit one's.
        if elf::is_elf32(&bytes) {
            continue;
        }
        let at = |e: String| format!("{}: {e}", entry.path.display());
        if let Some(elf) = elf::read(bytes.as_slice()).map_err(at)? {
            check_machine(&elf, arch).map_err(at)?;
            bundles_loader = true;
        }
    }
    if bundles_loader {
        return Ok(Some(Abi::Bundled));
    }
    let mut abi = None;
    for entry in entries
        .iter()
        .filter(|entry| entry.kind == AppImageEntryKind::File && entry.size > 64)
    {
        let bytes = image.read_entry(entry).map_err(|e| e.to_string())?;
        if let Some(elf) = elf::read(bytes.as_slice())? {
            let found =
                elf_abi(&elf, arch).map_err(|e| format!("{}: {e}", entry.path.display()))?;
            abi = Some(abi.map_or(found.clone(), |a| combine(a, found)));
        }
    }
    Ok(abi)
}

/// Returns every offset at or after `from` where `magic` starts in the file
/// at `path`.
fn find_all(path: &Path, magic: &[u8], from: u64) -> Result<Vec<u64>, String> {
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    file.seek(SeekFrom::Start(from))
        .map_err(|e| e.to_string())?;
    let mut found = Vec::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut carry: Vec<u8> = Vec::new();
    let mut start = from;
    loop {
        let n = file.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            return Ok(found);
        }
        let mut window = std::mem::take(&mut carry);
        window.extend_from_slice(&buf[..n]);
        for at in window
            .windows(magic.len())
            .enumerate()
            .filter(|(_, w)| *w == magic)
            .map(|(i, _)| i)
        {
            found.push(start + at as u64);
        }
        let keep = (magic.len() - 1).min(window.len());
        start += (window.len() - keep) as u64;
        carry = window[window.len() - keep..].to_vec();
    }
}

/// Measures an archive by the files it installs: a onelf or an AppImage
/// among them makes the artifact one, and plain programs keep it a binary.
fn archive(path: &Path, artifact: &Artifact, scratch: &Path) -> Result<Measured, String> {
    if artifact.install.is_empty() {
        return Err("it is an archive, so it needs `install`".to_owned());
    }
    extract(path, scratch)?;
    let root = scratch.join(&artifact.root);
    if !root.is_dir() {
        return Err(format!("the archive has no directory `{}`", artifact.root));
    }

    // The installer takes a source only as a regular file or a directory
    // that no link leads to, and moves a directory with everything in it.
    let mut files = Vec::new();
    let sources: Vec<&String> = artifact.install.keys().collect();
    for source in &sources {
        let shown = join(&artifact.root, source);
        if let Some(outer) = sources
            .iter()
            .find(|o| o != &source && Path::new(source.as_str()).starts_with(o.as_str()))
        {
            return Err(format!(
                "`{shown}` is inside `{}`, which is installed whole",
                join(&artifact.root, outer)
            ));
        }
        if through_link(scratch, &shown) {
            return Err(format!(
                "`{shown}` is reached through a symbolic link, which installing does not follow"
            ));
        }
        let at = root.join(source);
        let meta =
            fs::symlink_metadata(&at).map_err(|_| format!("the archive has no `{shown}`"))?;
        if meta.is_dir() {
            walk(&at, &mut files)?;
        } else if meta.is_file() {
            files.push(at);
        } else {
            return Err(format!("`{shown}` is neither a file nor a directory"));
        }
    }

    // Sorted, so that the same contents always measure the same.
    files.sort();
    let mut programs = Vec::new();
    for file in files {
        let opened = File::open(&file).map_err(|e| e.to_string())?;
        let relative = file.strip_prefix(scratch).unwrap_or(&file).to_path_buf();
        let elf = elf::read(&opened).map_err(|e| format!("{}: {e}", relative.display()))?;
        if let Some(elf) = elf {
            programs.push((file, relative, elf));
        }
    }
    // A loader serves the files installed beside it, so one that the
    // recipe leaves behind serves nothing.
    let bundles_loader = programs.iter().any(|(file, ..)| {
        file.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(is_loader)
    });
    // A bundle serves only itself, so what the other programs need from
    // the host is kept apart, and decides the abi whenever there is any.
    let mut format = Format::Binary;
    let mut bundled = false;
    let mut host = Abi::Static;
    for (file, relative, elf) in programs {
        let at = |e: String| format!("{}: {e}", relative.display());
        check_machine(&elf, artifact.arch).map_err(at)?;
        let found = match packing_of(&file).map_err(at)? {
            Packing::Onelf => {
                format = Format::Onelf;
                Abi::Bundled
            }
            Packing::Appimage => {
                format = Format::Appimage;
                appimage_abi(&file, artifact.arch).map_err(at)?
            }
            _ if bundles_loader => Abi::Bundled,
            _ => elf_abi(&elf, artifact.arch).map_err(at)?,
        };
        match found {
            Abi::Bundled => bundled = true,
            found => host = combine(host, found),
        }
    }
    let abi = if bundled && host == Abi::Static {
        Abi::Bundled
    } else {
        host
    };
    Ok(Measured {
        format,
        abi,
    })
}

fn join(root: &str, path: &str) -> String {
    if root.is_empty() {
        path.to_owned()
    } else {
        format!("{root}/{path}")
    }
}

/// Extracts the archive at `path` into `into`, leaving every directory
/// writable: an archive can ship read-only ones, which nothing could then
/// remove.
pub(crate) fn extract(path: &Path, into: &Path) -> Result<(), String> {
    fs::create_dir_all(into).map_err(|e| e.to_string())?;
    compak::extract_archive(path, into).map_err(|e| e.to_string())?;
    writable(into)
}

fn writable(dir: &Path) -> Result<(), String> {
    let mut permissions = fs::metadata(dir).map_err(|e| e.to_string())?.permissions();
    permissions.set_mode(permissions.mode() | 0o700);
    fs::set_permissions(dir, permissions).map_err(|e| format!("{}: {e}", dir.display()))?;
    for entry in fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        if entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            writable(&entry.path())?;
        }
    }
    Ok(())
}

/// Whether `path`, or a directory on the way to it, is a symbolic link
/// under `base`.
fn through_link(base: &Path, path: &str) -> bool {
    let mut at = base.to_path_buf();
    Path::new(path).components().any(|component| {
        at.push(component);
        fs::symlink_metadata(&at).is_ok_and(|m| m.file_type().is_symlink())
    })
}

/// Adds every regular file under `dir` to `out`, without following links.
pub(crate) fn walk(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    for entry in fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        if kind.is_dir() {
            walk(&entry.path(), out)?;
        } else if kind.is_file() {
            out.push(entry.path());
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "measure_tests.rs"]
mod tests;
