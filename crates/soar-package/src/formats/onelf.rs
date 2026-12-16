//! onelf format handling.
//!
//! onelf packs a directory into a self-extracting ELF binary with a trailing
//! footer, a zstd-compressed manifest, and a compressed payload section. Desktop
//! and icon resources follow the `.onelf/` convention, which makes them cheap to
//! locate and extract for desktop integration.

use std::{
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};

use onelf_format::{Entry, EntryKind, FOOTER_SIZE, Footer, Manifest};
use soar_utils::path::is_safe_component;
use stipplefs::{
    read::{Image, Reader},
    source::FileSource,
};

use super::common::{
    desktop_entry_name, managed_icon_name, symlink_desktop_with_config, symlink_icon_with_mode,
};
use crate::{
    error::{ErrorContext, PackageError, Result},
    traits::PackageExt,
};

fn invalid<S: Into<String>>(msg: S) -> PackageError {
    PackageError::Custom(msg.into())
}

/// Largest decompressed manifest accepted. A real one takes a few kilobytes
/// per thousand files.
const MAX_MANIFEST_SIZE: u64 = 64 * 1024 * 1024;

/// Largest resource extracted for desktop integration. Desktop files and
/// icons are kilobytes.
const MAX_RESOURCE_SIZE: u64 = 16 * 1024 * 1024;

/// Checks that `len` bytes at `offset` lie inside a file of `file_size`
/// bytes, so a size read from the file cannot drive an allocation the file
/// itself could not fill.
fn span(offset: u64, len: u64, file_size: u64, what: &str) -> Result<usize> {
    offset
        .checked_add(len)
        .filter(|end| *end <= file_size)
        .and_then(|_| usize::try_from(len).ok())
        .ok_or_else(|| invalid(format!("onelf {what} lies outside the file")))
}

fn file_size(file: &File) -> Result<u64> {
    Ok(file
        .metadata()
        .with_context(|| "reading onelf file metadata".to_string())?
        .len())
}

/// Reads and verifies the footer and manifest from an onelf binary.
fn read_footer_and_manifest(file: &mut File) -> Result<(Footer, Manifest)> {
    let file_size = file_size(file)?;
    if file_size < FOOTER_SIZE as u64 {
        return Err(invalid("file too small for onelf footer"));
    }

    file.seek(SeekFrom::End(-(FOOTER_SIZE as i64)))
        .with_context(|| "seeking to onelf footer".to_string())?;
    let mut footer_buf = [0u8; FOOTER_SIZE];
    file.read_exact(&mut footer_buf)
        .with_context(|| "reading onelf footer".to_string())?;
    let footer = Footer::from_bytes(&footer_buf)
        .map_err(|e| invalid(format!("invalid onelf footer: {e}")))?;

    let compressed_len = span(
        footer.manifest_offset,
        footer.manifest_compressed,
        file_size,
        "manifest",
    )?;
    if footer.manifest_original > MAX_MANIFEST_SIZE {
        return Err(invalid("onelf manifest is too large"));
    }
    file.seek(SeekFrom::Start(footer.manifest_offset))
        .with_context(|| "seeking to onelf manifest".to_string())?;
    let mut manifest_compressed = vec![0u8; compressed_len];
    file.read_exact(&mut manifest_compressed)
        .with_context(|| "reading onelf manifest".to_string())?;

    let manifest_bytes =
        zstd::bulk::decompress(&manifest_compressed, footer.manifest_original as usize)
            .map_err(|e| invalid(format!("onelf manifest decompression failed: {e}")))?;

    let checksum = onelf_format::manifest::manifest_checksum(&manifest_bytes)
        .map_err(|e| invalid(e.to_string()))?;
    if checksum != footer.manifest_checksum {
        return Err(invalid("onelf manifest checksum mismatch"));
    }

    let manifest = Manifest::deserialize(&manifest_bytes)
        .map_err(|e| invalid(format!("invalid onelf manifest: {e}")))?;
    Ok((footer, manifest))
}

/// Reads the optional zstd dictionary described by `footer`.
fn read_dict(file: &mut File, footer: &Footer) -> Result<Option<Vec<u8>>> {
    if footer.dict_size == 0 {
        return Ok(None);
    }
    let len = span(
        footer.dict_offset,
        footer.dict_size.into(),
        file_size(file)?,
        "dictionary",
    )?;
    file.seek(SeekFrom::Start(footer.dict_offset))
        .with_context(|| "seeking to onelf dictionary".to_string())?;
    let mut buf = vec![0u8; len];
    file.read_exact(&mut buf)
        .with_context(|| "reading onelf dictionary".to_string())?;
    Ok(Some(buf))
}

/// How the payload section turns an entry's blocks back into its content.
enum Payload<'a> {
    /// Separately compressed zstd blocks, with the package's dictionary if it
    /// has one, or raw bytes when the footer says the payload is stored.
    Blocks(Option<Vec<u8>>),
    /// A stipplefs image. A block is then a slice of a file in the image:
    /// `compressed_size` is the file's inode, `payload_offset` where the
    /// slice starts within it, and `original_size` its length.
    Stipple(Box<Reader<'a>>),
}

/// Opens the stipplefs image a stipple payload is stored as.
///
/// The image's own metadata limit is far above anything a package needs, so
/// it is held to the manifest's.
fn open_image(file: &File, footer: &Footer) -> Result<Image<'static>> {
    let file = file
        .try_clone()
        .with_context(|| "opening onelf payload".to_string())?;
    let mut image = FileSource::new(file)
        .and_then(|source| Image::new(source, footer.payload_offset, footer.payload_size))
        .map_err(|e| invalid(format!("invalid onelf stipplefs payload: {e}")))?;
    image.set_metadata_limit(MAX_MANIFEST_SIZE);
    Ok(image)
}

/// The payload `footer` describes, read through `image` when it is a
/// stipplefs payload. The image is opened by the caller, since the
/// payload's reader borrows it.
fn open_payload<'a>(
    file: &mut File,
    footer: &Footer,
    image: Option<&'a Image<'static>>,
) -> Result<Payload<'a>> {
    match image {
        Some(image) => {
            Ok(Payload::Stipple(Box::new(image.reader().map_err(|e| {
                invalid(format!("invalid onelf stipplefs payload: {e}"))
            })?)))
        }
        None => Ok(Payload::Blocks(read_dict(file, footer)?)),
    }
}

/// Reads the file at the package-relative `path` out of the onelf binary
/// at `file_path`, or `None` when the package holds no file there.
///
/// The same bounds apply as for desktop integration: a file larger than a
/// desktop resource is refused.
///
/// # Errors
///
/// Returns [`PackageError`] if `file_path` is not a readable onelf binary
/// or the file cannot be read out of its payload.
pub fn read_file(file_path: &Path, path: &str) -> Result<Option<Vec<u8>>> {
    let mut file =
        File::open(file_path).with_context(|| format!("opening {}", file_path.display()))?;
    let (footer, manifest) = read_footer_and_manifest(&mut file)?;
    let Some(idx) = find_entry_by_path(&manifest, path) else {
        return Ok(None);
    };
    let image = footer
        .is_stipple()
        .then(|| open_image(&file, &footer))
        .transpose()?;
    let payload = open_payload(&mut file, &footer, image.as_ref())?;
    decompress_entry(&mut file, &footer, &manifest.entries[idx], &payload).map(Some)
}

/// Decompresses a single file entry from the payload section.
///
/// The entry's total size is checked against [`MAX_RESOURCE_SIZE`] and every
/// block against the file before anything is allocated, so a malformed or
/// hostile entry cannot claim more memory than it is worth.
fn decompress_entry(
    file: &mut File,
    footer: &Footer,
    entry: &Entry,
    payload: &Payload,
) -> Result<Vec<u8>> {
    let file_size = file_size(file)?;
    let stored = footer.is_stored() && matches!(payload, Payload::Blocks(_));
    let total = entry
        .blocks
        .iter()
        .map(|block| {
            if stored {
                block.compressed_size
            } else {
                block.original_size
            }
        })
        .try_fold(0u64, u64::checked_add)
        .filter(|total| *total <= MAX_RESOURCE_SIZE)
        .ok_or_else(|| invalid("onelf resource is too large"))?;

    let mut result = Vec::with_capacity(total as usize);
    for block in &entry.blocks {
        let dict = match payload {
            Payload::Blocks(dict) => dict.as_deref(),
            Payload::Stipple(reader) => {
                let ino = u32::try_from(block.compressed_size)
                    .map_err(|_| invalid("onelf block names an inode outside the image"))?;
                let start = result.len();
                result.resize(start + block.original_size as usize, 0);
                let read = reader
                    .read(ino, block.payload_offset, &mut result[start..])
                    .map_err(|e| invalid(format!("reading onelf stipplefs payload: {e}")))?;
                if start + read != result.len() {
                    return Err(invalid("onelf block size mismatch"));
                }
                continue;
            }
        };
        let offset = footer
            .payload_offset
            .checked_add(block.payload_offset)
            .ok_or_else(|| invalid("onelf payload block lies outside the file"))?;
        let compressed_len = span(offset, block.compressed_size, file_size, "payload block")?;
        file.seek(SeekFrom::Start(offset))
            .with_context(|| "seeking to onelf payload block".to_string())?;
        let mut compressed = vec![0u8; compressed_len];
        file.read_exact(&mut compressed)
            .with_context(|| "reading onelf payload block".to_string())?;

        if stored {
            result.extend_from_slice(&compressed);
            continue;
        }

        let cap = block.original_size as usize;
        let decompressed = if let Some(d) = dict {
            let mut dec = zstd::bulk::Decompressor::with_dictionary(d)
                .with_context(|| "initializing onelf decompressor".to_string())?;
            dec.decompress(&compressed, cap)
                .map_err(|e| invalid(format!("onelf block decompression failed: {e}")))?
        } else {
            zstd::bulk::decompress(&compressed, cap)
                .map_err(|e| invalid(format!("onelf block decompression failed: {e}")))?
        };
        if decompressed.len() != cap {
            return Err(invalid("onelf block size mismatch"));
        }
        result.extend_from_slice(&decompressed);
    }
    Ok(result)
}

/// Finds the entry index of a file at the given package-relative path.
fn find_entry_by_path(manifest: &Manifest, path: &str) -> Option<usize> {
    manifest
        .entries
        .iter()
        .enumerate()
        .filter(|(_, e)| e.kind == EntryKind::File)
        .find(|(i, _)| manifest.entry_path(*i) == path)
        .map(|(i, _)| i)
}

/// Resolves the icon entry for `entrypoint`, falling back to the package default.
fn resolve_icon(manifest: &Manifest, entrypoint: &str) -> Option<usize> {
    let candidates = [
        format!(".onelf/icons/{entrypoint}.svg"),
        format!(".onelf/icons/{entrypoint}.png"),
        ".onelf/icons/default.svg".to_string(),
        ".onelf/icons/default.png".to_string(),
    ];
    candidates
        .iter()
        .find_map(|path| find_entry_by_path(manifest, path))
}

/// Resolves the desktop entry for `entrypoint`.
///
/// Only the default entrypoint falls back to the package default, so the
/// other entrypoints do not each repeat it as a menu entry of their own.
fn resolve_desktop(manifest: &Manifest, entrypoint: &str, is_default: bool) -> Option<usize> {
    find_entry_by_path(manifest, &format!(".onelf/desktop/{entrypoint}.desktop")).or_else(|| {
        is_default
            .then(|| find_entry_by_path(manifest, ".onelf/desktop/default.desktop"))
            .flatten()
    })
}

/// Returns the name of the manifest's default entrypoint, or an empty string.
fn default_entrypoint_name(manifest: &Manifest) -> String {
    manifest
        .entrypoints
        .get(manifest.header.default_entrypoint as usize)
        .map(|ep| manifest.get_string(ep.name).to_string())
        .unwrap_or_default()
}

/// Integrates an onelf package by extracting its embedded resources.
///
/// This function extracts the icon and desktop files that onelf stores under
/// the `.onelf/` convention and sets up the appropriate symlinks for desktop
/// integration, reusing soar's shared symlink helpers. Every entrypoint with
/// a desktop entry of its own is linked, so a package can ship a hidden CLI
/// entry and a visible GUI one.
///
/// # Arguments
///
/// * `install_dir` - Directory where the package is installed
/// * `file_path` - Path to the onelf binary
/// * `package` - Package metadata
/// * `has_icon` - Whether an icon was already found in the install directory
/// * `pkg_icon_name` - Managed name of the already-linked icon that matches this
///   package, if there is one
/// * `has_desktop` - Whether a desktop file was already found
///
/// # Errors
///
/// Returns [`PackageError`] if extraction or symlink creation fails.
pub async fn integrate_onelf<P: AsRef<Path>, T: PackageExt>(
    install_dir: P,
    file_path: P,
    package: &T,
    has_icon: bool,
    pkg_icon_name: Option<&str>,
    has_desktop: bool,
    config: &soar_config::config::Config,
) -> Result<()> {
    if has_icon && has_desktop {
        return Ok(());
    }

    let install_dir = install_dir.as_ref();
    let pkg_name = package.pkg_name();
    let file_path = file_path.as_ref();

    let mut file =
        File::open(file_path).with_context(|| format!("opening {}", file_path.display()))?;
    let (footer, manifest) = read_footer_and_manifest(&mut file)?;
    let image = footer
        .is_stipple()
        .then(|| open_image(&file, &footer))
        .transpose()?;
    let payload = open_payload(&mut file, &footer, image.as_ref())?;
    let default_ep = default_entrypoint_name(&manifest);

    // The default entrypoint's desktop keeps its `{pkg_name}.desktop` name,
    // the name the walk-based flow keys on; the rest are named after their
    // entrypoint. The first entrypoint to claim a stem wins.
    let mut desktops: Vec<(String, String, PathBuf)> = Vec::new();
    let mut seen_stems = std::collections::HashSet::new();
    if !has_desktop {
        for ep in &manifest.entrypoints {
            let ep_name = manifest.get_string(ep.name);
            let is_default = ep_name == default_ep;
            // Any other entrypoint names files in the install directory.
            if !is_default && !is_safe_component(ep_name) {
                continue;
            }
            let Some(idx) = resolve_desktop(&manifest, ep_name, is_default) else {
                continue;
            };
            let stem = if is_default {
                pkg_name.to_string()
            } else {
                ep_name.to_string()
            };
            if !seen_stems.insert(stem.clone()) {
                continue;
            }
            let dest = install_dir.join(format!("{stem}.desktop"));
            let desktop_data =
                decompress_entry(&mut file, &footer, &manifest.entries[idx], &payload)?;
            fs::write(&dest, &desktop_data)
                .with_context(|| format!("writing desktop file to {}", dest.display()))?;
            desktops.push((stem, ep_name.to_string(), dest));
        }
    }

    for (stem, ep_name, dest) in &desktops {
        // The icon is named after the desktop entry's `Name`, so entries
        // sharing the package default still keep distinct names.
        let content = fs::read_to_string(dest).ok();
        let managed = content
            .as_deref()
            .and_then(desktop_entry_name)
            .map_or_else(|| stem.clone(), |name| managed_icon_name(name, stem));

        // An icon the walk already linked under the package's own stem wins
        // for the default entry; otherwise the entrypoint's own icon, or the
        // package default, is extracted and linked.
        let icon = if stem == pkg_name && has_icon {
            pkg_icon_name.map(str::to_string)
        } else if let Some(idx) = resolve_icon(&manifest, ep_name) {
            let ext = if manifest.entry_path(idx).ends_with(".svg") {
                "svg"
            } else {
                "png"
            };
            let icon_data = decompress_entry(&mut file, &footer, &manifest.entries[idx], &payload)?;
            let icon_dest = install_dir.join(format!("{stem}.{ext}"));
            fs::write(&icon_dest, &icon_data)
                .with_context(|| format!("writing icon to {}", icon_dest.display()))?;
            symlink_icon_with_mode(&icon_dest, &managed, config.is_system())?;
            Some(managed)
        } else {
            None
        };

        symlink_desktop_with_config(install_dir, dest, package, icon.as_deref(), None, config)?;
    }

    // A package may ship an icon with no desktop entry at all; it is still
    // linked under the package's own name.
    if desktops.is_empty()
        && !has_icon
        && let Some(idx) = resolve_icon(&manifest, &default_ep)
    {
        let ext = if manifest.entry_path(idx).ends_with(".svg") {
            "svg"
        } else {
            "png"
        };
        let icon_data = decompress_entry(&mut file, &footer, &manifest.entries[idx], &payload)?;
        let icon_dest = install_dir.join(format!("{pkg_name}.{ext}"));
        fs::write(&icon_dest, &icon_data)
            .with_context(|| format!("writing icon to {}", icon_dest.display()))?;
        symlink_icon_with_mode(&icon_dest, pkg_name, config.is_system())?;
    }

    Ok(())
}

#[cfg(test)]
#[path = "onelf_tests.rs"]
mod tests;
