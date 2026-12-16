//! Package format detection and handling.
//!
//! This module provides functionality for detecting package formats based on
//! magic bytes and handling format-specific operations like desktop integration.

pub mod appimage;
pub mod common;
pub mod onelf;
pub mod wrappe;

use std::io::{BufReader, ErrorKind, Read, Seek, SeekFrom};

use onelf_format::{
    END_MAGIC as ONELF_END_MAGIC, FOOTER_SIZE as ONELF_FOOTER_SIZE, MAGIC as ONELF_MAGIC,
};

use crate::error::{PackageError, Result};

/// Magic bytes for ELF executables.
pub const ELF_MAGIC_BYTES: [u8; 4] = [0x7f, 0x45, 0x4c, 0x46];

/// Magic bytes for AppImage format (at offset 8).
pub const APPIMAGE_MAGIC_BYTES: [u8; 4] = [0x41, 0x49, 0x02, 0x00];

/// Magic bytes for FlatImage format (at offset 8).
pub const FLATIMAGE_MAGIC_BYTES: [u8; 4] = [0x46, 0x49, 0x01, 0x00];

/// Magic bytes for RunImage format (at offset 8).
pub const RUNIMAGE_MAGIC_BYTES: [u8; 4] = [0x52, 0x49, 0x02, 0x00];

/// Magic bytes for Wrappe format (at offset file_size - 801).
pub const WRAPPE_MAGIC_BYTES: [u8; 8] = [0x50, 0x45, 0x33, 0x44, 0x41, 0x54, 0x41, 0x00];

/// Magic bytes for PNG images.
pub const PNG_MAGIC_BYTES: [u8; 8] = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];

/// Magic bytes for SVG images.
pub const SVG_MAGIC_BYTES: [u8; 4] = [0x3c, 0x73, 0x76, 0x67];

/// Supported package formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageFormat {
    /// AppImage format - self-contained Linux application.
    AppImage,
    /// FlatImage format.
    FlatImage,
    /// RunImage format.
    RunImage,
    /// Wrappe format - Windows PE wrapper.
    Wrappe,
    /// onelf format - self-extracting single binary.
    Onelf,
    /// Standard ELF executable.
    ELF,
    /// Unknown or unsupported format.
    Unknown,
}

/// Detects the package format by reading magic bytes from the file.
///
/// # Arguments
///
/// * `file` - A buffered reader with seek capability
///
/// # Returns
///
/// The detected [`PackageFormat`], or [`PackageFormat::Unknown`] if the format
/// cannot be determined.
///
/// # Errors
///
/// Returns [`PackageError`] if reading or seeking fails.
pub fn get_file_type<T>(file: &mut BufReader<T>) -> Result<PackageFormat>
where
    T: Read + Seek,
{
    let mut magic_bytes = [0u8; 12];
    match file.read_exact(&mut magic_bytes) {
        Ok(()) => {}
        Err(err) if err.kind() == ErrorKind::UnexpectedEof => {
            file.rewind().map_err(|_| PackageError::SeekError)?;
            return Ok(PackageFormat::Unknown);
        }
        Err(_) => return Err(PackageError::MagicBytesError),
    }

    if magic_bytes[8..] == APPIMAGE_MAGIC_BYTES {
        return Ok(PackageFormat::AppImage);
    }
    if magic_bytes[8..] == FLATIMAGE_MAGIC_BYTES {
        return Ok(PackageFormat::FlatImage);
    }
    if magic_bytes[8..] == RUNIMAGE_MAGIC_BYTES {
        return Ok(PackageFormat::RunImage);
    }

    // Check for Wrappe format - magic bytes are at offset (file_size - 801)
    let file_size = file
        .seek(SeekFrom::End(0))
        .map_err(|_| PackageError::SeekError)?;

    // Wrappe magic bytes require at least 801 bytes (offset from end) + 8 bytes (magic)
    if file_size >= 801 {
        let start = file_size - 801;
        file.seek(SeekFrom::Start(start))
            .map_err(|_| PackageError::SeekError)?;

        let mut wrappe_magic = [0u8; 8];
        file.read_exact(&mut wrappe_magic)
            .map_err(|_| PackageError::MagicBytesError)?;

        if wrappe_magic == WRAPPE_MAGIC_BYTES {
            file.rewind().map_err(|_| PackageError::SeekError)?;
            return Ok(PackageFormat::Wrappe);
        }
    }

    // onelf packages are ELF binaries with a trailing footer. Detect the footer
    // at (file_size - FOOTER_SIZE) so they resolve to Onelf rather than ELF.
    if file_size >= ONELF_FOOTER_SIZE as u64 {
        file.seek(SeekFrom::Start(file_size - ONELF_FOOTER_SIZE as u64))
            .map_err(|_| PackageError::SeekError)?;
        let mut footer = [0u8; ONELF_FOOTER_SIZE];
        file.read_exact(&mut footer)
            .map_err(|_| PackageError::MagicBytesError)?;
        if footer[..8] == ONELF_MAGIC && footer[68..76] == ONELF_END_MAGIC {
            file.rewind().map_err(|_| PackageError::SeekError)?;
            return Ok(PackageFormat::Onelf);
        }
    }

    file.rewind().map_err(|_| PackageError::SeekError)?;

    if magic_bytes[..4] == ELF_MAGIC_BYTES {
        return Ok(PackageFormat::ELF);
    }

    Ok(PackageFormat::Unknown)
}

#[cfg(test)]
#[path = "mod_tests.rs"]
mod tests;
