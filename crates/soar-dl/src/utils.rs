use std::{
    fs::{File, OpenOptions},
    io::{Seek as _, SeekFrom},
    os::unix::fs::OpenOptionsExt as _,
    path::{Path, PathBuf},
};

use nix::libc;
use percent_encoding::percent_decode_str;
use ureq::http::HeaderValue;
use url::Url;

use crate::error::DownloadError;

/// Extracts the final path segment from a URL as a filename.
///
/// Returns `Some(String)` containing the last non-empty path segment if the URL
/// parses and its path has a non-empty final segment, otherwise `None`.
///
/// # Examples
///
/// ```
/// use soar_dl::utils::filename_from_url;
///
/// let name = filename_from_url("https://example.com/path/to/file.txt");
/// assert_eq!(name.as_deref(), Some("file.txt"));
///
/// let no_name = filename_from_url("https://example.com/path/to/");
/// assert_eq!(no_name, None);
///
/// let encoded = filename_from_url("https://example.com/..%2F..%2Ffile.txt");
/// assert_eq!(encoded.as_deref(), Some("file.txt"));
///
/// let invalid = filename_from_url("not a url");
/// assert_eq!(invalid, None);
/// ```
pub fn filename_from_url(url: &str) -> Option<String> {
    Url::parse(url).ok().and_then(|u| {
        u.path_segments()
            .and_then(|mut s| s.next_back())
            .and_then(|s| percent_decode_str(s).decode_utf8().ok())
            .and_then(|name| last_component(&name))
    })
}

/// The final path component of a name that a server or a URL chose, or `None`
/// when that is empty, only dots, or holds a NUL. The name is decoded first,
/// since an encoded separator would otherwise lead out of the directory that
/// the file is saved to.
fn last_component(name: &str) -> Option<String> {
    let name = name.rsplit(['/', '\\']).next().unwrap_or_default();
    (!name.trim_matches('.').is_empty() && !name.contains('\0')).then(|| name.to_string())
}

/// Extracts a filename from a `Content-Disposition` header value.
///
/// An RFC 5987 `filename*` parameter is preferred over a plain `filename`, and
/// parameter names match in any case. Only the final path component is kept,
/// and a name that is empty or only dots yields `None`.
///
/// # Examples
///
/// ```
/// use ureq::http::HeaderValue;
/// use soar_dl::utils;
///
/// let header = HeaderValue::from_static("attachment; filename=\"example.txt\"");
/// assert_eq!(utils::filename_from_header(&header), Some("example.txt".to_string()));
///
/// let header = HeaderValue::from_static("attachment; FILENAME*=UTF-8''na%C3%AFve.txt");
/// assert_eq!(utils::filename_from_header(&header), Some("na\u{ef}ve.txt".to_string()));
/// ```
pub fn filename_from_header(value: &HeaderValue) -> Option<String> {
    let mut plain = None;
    let mut extended = None;
    for param in value.to_str().ok()?.split(';') {
        let Some((key, value)) = param.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim().trim_matches('"');
        if key.eq_ignore_ascii_case("filename*") {
            extended = value.splitn(3, '\'').nth(2).and_then(|encoded| {
                percent_decode_str(encoded)
                    .decode_utf8()
                    .ok()
                    .map(|name| name.into_owned())
            });
        } else if key.eq_ignore_ascii_case("filename") {
            plain = Some(value.to_string());
        }
    }

    last_component(&extended.or(plain)?)
}

/// Opens a download's output at `path` for writing, refusing to follow a
/// symlink planted there or to write into anything but a regular file.
///
/// With `resume_pos`, the existing file is cut back to that offset, dropping
/// whatever was written past the last checkpoint. A file shorter than the
/// offset no longer matches its resume state and yields
/// [`DownloadError::ResumeMismatch`]. Without it the file is created or
/// truncated.
pub(crate) fn open_output(path: &Path, resume_pos: Option<u64>) -> Result<File, DownloadError> {
    let mut options = OpenOptions::new();
    options.write(true).custom_flags(libc::O_NOFOLLOW);
    if resume_pos.is_none() {
        options.create(true).truncate(true);
    }

    let mut file = options.open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(
            std::io::Error::other(format!("{} is not a regular file", path.display())).into(),
        );
    }

    if let Some(pos) = resume_pos {
        if metadata.len() < pos {
            return Err(DownloadError::ResumeMismatch);
        }
        file.set_len(pos)?;
        file.seek(SeekFrom::End(0))?;
    }
    Ok(file)
}

/// Opens or creates an output without truncating it, refusing symlinks and
/// non-regular files.
pub(crate) fn open_untruncated(path: &Path) -> Result<File, DownloadError> {
    let file = OpenOptions::new()
        .write(true)
        .create(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    if !file.metadata()?.is_file() {
        return Err(
            std::io::Error::other(format!("{} is not a regular file", path.display())).into(),
        );
    }
    Ok(file)
}

/// Opens an existing download output at `path` for in-place writes, refusing
/// to follow a symlink planted there or to write into anything but a regular
/// file.
///
/// Segmented downloads write this way: the file is already allocated to its
/// full size and workers fill their own byte ranges inside it.
pub(crate) fn open_existing(path: &Path) -> Result<File, DownloadError> {
    let mut options = OpenOptions::new();
    options.write(true).custom_flags(libc::O_NOFOLLOW);

    let file = options.open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(
            std::io::Error::other(format!("{} is not a regular file", path.display())).into(),
        );
    }
    Ok(file)
}

/// Compute the final file system path for a download based on an explicit output and inferred filenames.
///
/// The `output` argument can be:
/// - `Some("-")` to represent writing to stdout (path is `"-"`).
/// - A string ending with `'/'` to indicate a directory; a filename is chosen from `header_filename` or `url_filename`.
/// - A path that is an existing directory, in which case a filename is chosen from `header_filename` or `url_filename`.
/// - A file path (returned as-is).
///
/// If `output` is `None`, a filename is required from `header_filename` or
///
/// # Returns
///
/// `Ok(PathBuf)` with the resolved path, or `Err(DownloadError::NoFilename)` if a filename is required but neither `header_filename` nor `url_filename` is available.
///
/// # Examples
///
/// ```
/// use std::path::PathBuf;
/// use soar_dl::error::DownloadError;
/// use soar_dl::utils::resolve_output_path;
///
/// // explicit directory with trailing slash prefers header filename
/// let out = resolve_output_path(Some("downloads/"), Some("from_url.txt".into()), Some("from_header.txt".into())).unwrap();
/// assert_eq!(out, PathBuf::from("downloads").join("from_header.txt"));
///
/// // stdout shortcut
/// let out = resolve_output_path(Some("-"), None, None).unwrap();
/// assert_eq!(out, PathBuf::from("-"));
///
/// // no output given uses header or url filename
/// let out = resolve_output_path(None, Some("a.txt".into()), None).unwrap();
/// assert_eq!(out, PathBuf::from("a.txt"));
///
/// // error when no filename available
/// let _ = resolve_output_path(None, None, None).unwrap_err();
/// ```
pub fn resolve_output_path(
    output: Option<&str>,
    url_filename: Option<String>,
    header_filename: Option<String>,
) -> Result<PathBuf, DownloadError> {
    let filename = || header_filename.or(url_filename);

    match output {
        Some("-") => Ok(PathBuf::from("-")),
        Some(p) => {
            let path = PathBuf::from(p);
            if p.ends_with('/') || path.is_dir() {
                Ok(path.join(filename().ok_or(DownloadError::NoFilename)?))
            } else {
                Ok(path)
            }
        }
        None => {
            filename()
                .map(PathBuf::from)
                .ok_or(DownloadError::NoFilename)
        }
    }
}

#[cfg(test)]
#[path = "utils_tests.rs"]
mod tests;
