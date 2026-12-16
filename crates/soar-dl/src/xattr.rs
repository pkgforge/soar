use std::{fs::File, path::Path};

use tracing::warn;
use ureq::http::HeaderValue;
use xattr::FileExt as _;

use crate::{http::strong_etag, types::ResumeInfo};

const XATTR_RESUME_KEY: &str = "user.soar.resume";

pub(crate) fn resume_bytes(file: &File) -> std::io::Result<Option<Vec<u8>>> {
    file.get_xattr(XATTR_RESUME_KEY)
}

pub(crate) fn write_resume_file(file: &File, info: &ResumeInfo) -> std::io::Result<()> {
    file.set_xattr(XATTR_RESUME_KEY, &serde_json::to_vec(info)?)
}

pub(crate) fn finish_resume(file: &File) -> std::io::Result<()> {
    match resume_bytes(file) {
        Ok(Some(_)) => {
            file.sync_all()?;
            file.remove_xattr(XATTR_RESUME_KEY)
        }
        Ok(None) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::Unsupported => Ok(()),
        Err(err) => Err(err),
    }
}

/// Reads the `user.soar.resume` extended attribute from the given path and deserializes it into a `ResumeInfo`.
///
/// Returns `Some(ResumeInfo)` if the attribute exists and contains valid JSON; returns `None` if the attribute is missing, cannot be read, or fails to deserialize.
///
/// # Examples
///
/// ```
/// use soar_dl::xattr::read_resume;
///
/// // Attempt to read resume info from a file path.
/// if let Some(info) = read_resume("/path/to/file") {
///     let _ = info;
/// } else {
///     // no resume info available or it could not be parsed
/// }
/// ```
pub fn read_resume<P: AsRef<Path>>(path: P) -> Option<ResumeInfo> {
    xattr::get(path, XATTR_RESUME_KEY)
        .ok()
        .flatten()
        .and_then(|v| serde_json::from_slice(&v).ok())
}

/// Reads the resume state stored for `path`, keeping it only while it still
/// describes the file there.
///
/// The state is stale when `path` is not a regular file, is shorter than the
/// offset recorded, when that offset runs past the recorded total, or when the
/// recorded ETag could not be sent back in `If-Range`. Resuming from stale
/// state would pad the file or splice two versions of it together, so it is
/// dropped and the download starts over.
pub fn read_usable_resume(path: &Path) -> Option<ResumeInfo> {
    let info = read_resume(path)?;
    let usable = std::fs::symlink_metadata(path).is_ok_and(|meta| {
        meta.is_file()
            && meta.len() >= info.downloaded
            && (info.total == 0 || info.downloaded <= info.total)
            && info
                .etag
                .as_deref()
                .is_none_or(|tag| HeaderValue::from_str(tag).is_ok())
    });
    if usable {
        return Some(info);
    }

    warn!(path = %path.display(), "discarding stale resume state");
    if let Err(err) = remove_resume(path) {
        warn!(path = %path.display(), %err, "failed to clear resume state");
    }
    None
}

/// Whether a later download can continue from the resume state of `path`.
///
/// Every downloader resumes only with a strong ETag to send in `If-Range`.
/// A checkpoint without one, or one written before any byte arrived, marks
/// the partial file as soar's, but the next download has nothing to keep.
pub fn can_resume(path: &Path) -> bool {
    read_usable_resume(path).is_some_and(|info| {
        info.downloaded > 0 && info.etag.as_deref().and_then(strong_etag).is_some()
    })
}

/// Writes the provided `ResumeInfo` into the file's extended attribute `user.soar.resume`.
///
/// Serializes `info` to JSON and stores the resulting bytes in the extended attribute for `path`.
///
/// # Returns
///
/// `Ok(())` on success, or an `std::io::Error` if serialization or the xattr write fails.
///
/// # Examples
///
/// ```no_run
/// use soar_dl::xattr::write_resume;
/// use soar_dl::types::ResumeInfo;
///
/// let info = ResumeInfo {
///     downloaded: 1024,
///     total: 10240,
///     etag: Some("etag-value".into()),
///     last_modified: None,
///     segments: None,
/// };
/// let path = std::path::Path::new("/tmp/download.partial");
/// write_resume(path, &info).unwrap();
/// ```
pub fn write_resume<P: AsRef<Path>>(path: P, info: &ResumeInfo) -> std::io::Result<()> {
    xattr::set(path, XATTR_RESUME_KEY, &serde_json::to_vec(info)?)
}

/// Removes the stored resume extended attribute from the given path.
///
/// Returns `Ok(())` if the attribute was removed successfully, or an `Err` with the I/O error encountered.
///
/// # Examples
///
/// ```no_run
/// use std::path::Path;
/// use soar_dl::xattr::remove_resume;
///
/// // Call with any path; result indicates whether the xattr removal succeeded.
/// let _ = remove_resume(Path::new("/tmp/some_file"));
/// ```
pub fn remove_resume<P: AsRef<Path>>(path: P) -> std::io::Result<()> {
    if read_resume(&path).is_none() {
        return Ok(());
    }
    xattr::remove(path, XATTR_RESUME_KEY)
}

#[cfg(test)]
#[path = "xattr_tests.rs"]
mod tests;
