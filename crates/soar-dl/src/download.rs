use std::{
    collections::HashSet,
    fs::{self, File, Permissions},
    io::{Read as _, Write as _},
    os::unix::fs::{MetadataExt as _, PermissionsExt as _},
    path::{Path, PathBuf},
    sync::Arc,
};

use soar_utils::fs::is_elf;
use tracing::{debug, trace, warn};
use ureq::{
    Body,
    http::{
        Response,
        header::{CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_RANGE, ETAG},
    },
};

use crate::{
    error::DownloadError,
    http::{Http, RemoteInfo, strong_etag},
    oci::{verify_layer_digest, verify_or_remove_layer},
    segmented,
    staging::{FileIdentity, GuardedExtraction, StagedOutput},
    types::{OverwriteMode, Progress, ResumeInfo, SegmentProgress},
    utils::{
        filename_from_header, filename_from_url, open_existing, open_output, open_untruncated,
        resolve_output_path,
    },
    xattr::{finish_resume, read_usable_resume, resume_bytes, write_resume_file},
};

/// Connections one download uses by default. Where one stream is throttled
/// below the path's capacity, several in parallel add up.
const DEFAULT_CONNECTIONS: usize = 8;

/// Bytes a single-stream read loop takes from the network per read.
const READ_BUFFER: usize = 256 * 1024;

/// Who owns the output and checks a pre-existing file.
#[derive(PartialEq, Eq)]
pub(crate) enum DownloadTarget {
    User,
    /// Both the download cache and extraction scratch belong to the installer.
    Install,
}

/// One confirmed direct blob replacement. An automatic retry must not
/// inherit approval for a different destination or another writer's file.
#[derive(PartialEq, Eq)]
pub(crate) struct BlobApproval {
    path: PathBuf,
    directory: (u64, u64),
    original: FileIdentity,
}

impl BlobApproval {
    fn new(path: &Path, original: FileIdentity) -> std::io::Result<Self> {
        let path = std::path::absolute(path)?;
        let parent = path.parent().unwrap_or(&path).metadata()?;
        Ok(Self {
            path,
            directory: (parent.dev(), parent.ino()),
            original,
        })
    }
}

#[derive(Clone)]
pub struct Download {
    pub url: String,
    pub output: Option<String>,
    pub overwrite: OverwriteMode,
    pub extract: bool,
    pub extract_to: Option<PathBuf>,
    pub on_progress: Option<Arc<dyn Fn(Progress) + Send + Sync>>,
    pub ghcr_blob: bool,
    pub expected_checksum: Option<String>,
    /// Connections this download may open at once. One streams without
    /// ranges; more than one splits a range-capable server's file between
    /// them.
    pub connections: usize,
}

impl Download {
    /// Creates a new `Download` configured for the given URL with sensible defaults.
    ///
    /// The returned builder defaults to:
    /// - no explicit output path (downloaded filename will be resolved automatically),
    /// - `OverwriteMode::Prompt` for existing files,
    /// - extraction disabled,
    /// - no extraction destination,
    /// - no progress callback.
    ///
    /// # Examples
    ///
    /// ```
    /// use soar_dl::download::Download;
    ///
    /// let dl = Download::new("https://example.com/archive.tar.gz")
    ///     .output("archive.tar.gz");
    /// // `dl` is ready to call `execute()`
    /// ```
    pub fn new(url: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            output: None,
            overwrite: OverwriteMode::Prompt,
            extract: false,
            extract_to: None,
            on_progress: None,
            ghcr_blob: false,
            expected_checksum: None,
            connections: DEFAULT_CONNECTIONS,
        }
    }

    /// Sets how many connections this download may open at once.
    ///
    /// More than one lets a range-capable server's file be fetched in
    /// parallel segments; one streams a single response body. Zero is treated
    /// as one.
    ///
    /// # Examples
    ///
    /// ```
    /// use soar_dl::download::Download;
    ///
    /// let dl = Download::new("https://example.com/archive.tar.gz").connections(16);
    /// ```
    pub fn connections(mut self, connections: usize) -> Self {
        self.connections = connections.max(1);
        self
    }

    /// Sets the expected blake3 checksum (hex) to verify the downloaded file
    /// against before it is made executable or extracted.
    ///
    /// # Examples
    ///
    /// ```
    /// use soar_dl::download::Download;
    ///
    /// let _ = Download::new("https://example.com/file").checksum("abcdef123456");
    /// ```
    pub fn checksum(mut self, checksum: impl Into<String>) -> Self {
        self.expected_checksum = Some(checksum.into());
        self
    }

    /// Turns on GHCR blob support.
    ///
    /// When enabled, the `Authorization` header is set to `Bearer QQ==`
    ///
    /// # Examples
    ///
    /// ```
    /// use soar_dl::download::Download;
    ///
    /// let dl = Download::new("https://example.com/archive.tar.gz")
    ///     .ghcr_blob();
    /// ```
    pub fn ghcr_blob(mut self) -> Self {
        self.ghcr_blob = true;
        self
    }

    /// Sets the download output destination.
    ///
    /// The `output` value may be a filesystem path or `"-"` to write to stdout.
    ///
    /// # Returns
    ///
    /// The modified `Download` builder.
    ///
    /// # Examples
    ///
    /// ```
    /// use soar_dl::download::Download;
    ///
    /// let _ = Download::new("https://example.com/file").output("path/to/file");
    /// ```
    pub fn output(mut self, output: impl Into<String>) -> Self {
        self.output = Some(output.into());
        self
    }

    /// Sets how existing destination files are handled when performing the download.
    ///
    /// [`OverwriteMode::Skip`] resumes a checkpointed download or reuses a
    /// matching file. When an existing file without a checkpoint cannot be
    /// verified by checksum or size, its replacement is staged until the
    /// download and any requested extraction succeed. The same applies to
    /// confirmed and forced replacements. Force starts over even when a
    /// checkpoint exists, leaving it in place until publication.
    ///
    /// # Examples
    ///
    /// ```
    /// use soar_dl::download::Download;
    /// use soar_dl::types::OverwriteMode;
    ///
    /// let d = Download::new("https://example.com/file")
    ///     .overwrite(OverwriteMode::Force)
    ///     .output("file.bin");
    /// ```
    pub fn overwrite(mut self, overwrite: OverwriteMode) -> Self {
        self.overwrite = overwrite;
        self
    }

    /// Enable or disable extraction of the downloaded archive after a successful download.
    ///
    /// When set to `true`, the downloader will extract the downloaded archive to the configured
    /// extraction directory (or to the output file's parent directory if no extraction target was set).
    ///
    /// # Examples
    ///
    /// ```
    /// use soar_dl::download::Download;
    ///
    /// let dl = Download::new("https://example.com/archive.tar.gz")
    ///     .extract(true);
    /// ```
    pub fn extract(mut self, extract: bool) -> Self {
        self.extract = extract;
        self
    }

    /// Set the directory to extract a downloaded archive into.
    ///
    /// When `extract` is enabled on the downloader, the downloaded archive will be
    /// extracted into this path instead of the default (the downloaded file's
    /// parent directory).
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use soar_dl::download::Download;
    ///
    /// let dl = Download::new("https://example.com/archive.tar.gz")
    ///     .extract(true)
    ///     .extract_to("/tmp/my-extract-dir");
    /// ```
    pub fn extract_to(mut self, extract_to: impl Into<PathBuf>) -> Self {
        self.extract_to = Some(extract_to.into());
        self
    }

    /// Registers a progress callback that will be invoked with `Progress` events during the download lifecycle.
    ///
    /// The provided closure is stored and called for events such as `Progress::Starting`, `Progress::Chunk`, and `Progress::Complete`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use soar_dl::download::Download;
    /// use soar_dl::types::Progress;
    ///
    /// let _dl = Download::new("https://example.com/file")
    ///     .progress(|event: Progress| match event {
    ///         Progress::Starting { total } => eprintln!("starting, total={}", total),
    ///         Progress::Chunk { total, current } => eprintln!("downloaded {} (+{})", total, current),
    ///         Progress::Complete { total } => eprintln!("complete, total={}", total),
    ///         _ => {}
    ///     });
    /// ```
    pub fn progress<F>(mut self, on_progress: F) -> Self
    where
        F: Fn(Progress) + Send + Sync + 'static,
    {
        self.on_progress = Some(Arc::new(on_progress));
        self
    }

    /// Performs the configured download and returns the final output path.
    ///
    /// The method downloads the URL configured in this `Download` instance to the resolved
    /// output location (or to stdout when the configured output is `"-"`). It creates parent
    /// directories as needed, respects the configured overwrite mode (skip, force, or prompt),
    /// supports resuming interrupted downloads when resume metadata is available, and persists
    /// resume state during an active download. After a successful download, it clears any
    /// stored resume metadata and sets the executable bit on ELF binaries. If extraction was
    /// requested, it then extracts the archive into the configured destination directory.
    ///
    /// # Returns
    ///
    /// `Ok(PathBuf)` containing the filesystem path to the downloaded file (or `PathBuf::from("-")`
    /// when written to stdout), or `Err(DownloadError)` on failure.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use soar_dl::download::Download;
    ///
    /// let dl = Download::new("https://example.com/archive.tar.gz")
    ///     .output("archive.tar.gz")
    ///     .extract(true);
    /// let path = dl.execute().expect("download failed");
    /// assert!(path.ends_with("archive.tar.gz"));
    /// ```
    pub fn execute(self) -> Result<PathBuf, DownloadError> {
        self.execute_to(DownloadTarget::User, None, &mut None)
    }

    /// Download and extract into a managed installation's private scratch.
    ///
    /// Set [`Self::output`] to the installer's cache file. Matching files
    /// are reused and partial downloads resume from their checkpoints.
    /// A retry can replace an unverified file and extracted files left in
    /// `scratch`. Never use this for user-selected outputs.
    pub fn execute_for_install(self, scratch: &Path) -> Result<PathBuf, DownloadError> {
        if scratch.as_os_str().is_empty() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "expected an installation scratch directory",
            )
            .into());
        }
        self.overwrite(OverwriteMode::Skip)
            .extract(true)
            .extract_to(scratch)
            .execute_to(DownloadTarget::Install, None, &mut None)
    }

    /// Check a direct OCI blob's digest before publishing a replacement,
    /// or in place without cleanup when reusing a file.
    pub(crate) fn execute_to(
        self,
        target: DownloadTarget,
        blob_digest: Option<&str>,
        approval: &mut Option<BlobApproval>,
    ) -> Result<PathBuf, DownloadError> {
        debug!(url = self.url, "starting download");

        if let Some(ref cb) = self.on_progress {
            cb(Progress::Preparing);
        }

        // The installer may discard an unverified cache entry. Never infer
        // that path from a server-provided filename or a URL.
        if target == DownloadTarget::Install
            && self.output.as_deref().is_none_or(|name| {
                name.is_empty() || name == "-" || name.ends_with('/') || Path::new(name).is_dir()
            })
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "expected an explicit installation cache file",
            )
            .into());
        }

        if self.output.as_deref() == Some("-") {
            trace!("output is stdout");
            if self.expected_checksum.is_some() || blob_digest.is_some() {
                return Err(DownloadError::ChecksumOnStdout);
            }
            return self.download_to_stdout();
        }

        let needs_head = match self.output.as_deref() {
            None => true,
            Some("-") => false,
            Some(p) => {
                let path = Path::new(p);
                p.ends_with("/") || path.is_dir()
            }
        };

        let mut head_size = None;
        let mut remote: Option<RemoteInfo> = None;
        let (header_filename, url_filename) = if needs_head {
            trace!("performing HEAD request for filename");
            let resp = Http::head(&self.url)?;
            let info = RemoteInfo::from_head(&resp);
            head_size = info.size;
            remote = Some(info);
            (
                resp.headers()
                    .get(CONTENT_DISPOSITION)
                    .and_then(filename_from_header),
                filename_from_url(&self.url),
            )
        } else {
            (None, filename_from_url(&self.url))
        };

        let output_path =
            resolve_output_path(self.output.as_deref(), url_filename, header_filename)?;
        debug!(path = %output_path.display(), "resolved output path");

        // Recheck the original before even reading a checkpoint that
        // might now belong to a different download.
        let mut replacement = None;
        let resume_info = if let Some(approved) = approval {
            let original = FileIdentity::of(&output_path.symlink_metadata()?);
            if *approved != BlobApproval::new(&output_path, original)? {
                return Err(std::io::Error::other(format!(
                    "{} changed during download",
                    output_path.display()
                ))
                .into());
            }
            replacement = Some(StagedOutput::new(&output_path, Some(original))?);
            None
        } else if self.overwrite == OverwriteMode::Force {
            None
        } else {
            read_usable_resume(&output_path)
        };
        if resume_info.is_some() {
            trace!("found resume information from previous download");
        } else if replacement.is_none() && output_path.is_file() {
            let original = FileIdentity::of(&output_path.symlink_metadata()?);
            match self.overwrite {
                OverwriteMode::Skip => {
                    let complete = if let Some(digest) = blob_digest {
                        match verify_layer_digest(&output_path, digest) {
                            Ok(()) => true,
                            Err(DownloadError::DigestMismatch {
                                ..
                            }) if target == DownloadTarget::Install => false,
                            Err(err) => return Err(err),
                        }
                    } else {
                        self.is_complete(&output_path, head_size)
                    };
                    if complete {
                        debug!(path = %output_path.display(), "file exists, skipping download");
                        return Ok(output_path);
                    }
                    warn!(path = %output_path.display(), "existing file could not be verified, retrying download");
                }
                OverwriteMode::Prompt => {
                    let candidate = blob_digest
                        .map(|_| BlobApproval::new(&output_path, original))
                        .transpose()?;
                    if !prompt_overwrite(&output_path)? {
                        debug!(path = %output_path.display(), "user declined overwrite");
                        if let Some(digest) = blob_digest {
                            verify_layer_digest(&output_path, digest)?;
                        }
                        return Ok(output_path);
                    }
                    *approval = candidate;
                }
                OverwriteMode::Force => {}
            }
            if target == DownloadTarget::Install {
                // The installer owns this cache entry. Write directly so a
                // new checkpoint survives another interruption.
                fs::remove_file(&output_path)?;
            } else {
                replacement = Some(StagedOutput::new(&output_path, Some(original))?);
            }
        }

        if let Some(parent) = output_path.parent() {
            trace!(path = %parent.display(), "creating parent directories");
            std::fs::create_dir_all(parent)?;
        }

        let path = replacement
            .as_ref()
            .map_or(output_path.as_path(), StagedOutput::path);
        let file = self.download_to_file(path, resume_info, remote)?;

        if let Some(digest) = blob_digest {
            verify_or_remove_layer(path, digest)?;
        }
        if let Err(e) = self.verify_checksum(path) {
            fs::remove_file(path).ok();
            return Err(e);
        }

        let elf = is_elf(path);
        if elf {
            trace!(path = %output_path.display(), "detected ELF binary, setting executable permissions");
            file.set_permissions(Permissions::from_mode(0o755))?;
        }

        finish_resume(&file)?;

        // Extraction is driven by what the file actually is, not by what the
        // caller guessed it would be. compak detects by magic number, so an
        // ELF (an AppImage, say) is never mistaken for an archive even when
        // extraction was requested.
        if self.extract {
            match compak::detect_from_file(path) {
                Err(
                    err @ compak::error::ArchiveError::Io {
                        ..
                    },
                ) => return Err(err.into()),
                Ok(format) => {
                    let extract_dir = self
                        .extract_to
                        .unwrap_or_else(|| output_directory(&output_path));
                    debug!(archive = %output_path.display(), dest = %extract_dir.display(),
                           ?format, "extracting archive");
                    // A failure here fails the install. A bare .gz of a single
                    // file shares its magic number with the tar-wrapped form,
                    // but detection decompresses far enough to tell the two
                    // apart, so what is left is a download that really is
                    // broken, and swallowing that installs an empty package.
                    if let Some(stage) = &replacement {
                        stage.check_destination()?;
                        // A member must not replace the archive before it is published.
                        let archive = stage.canonical_destination()?;
                        let extraction =
                            GuardedExtraction::new(&extract_dir, HashSet::from([archive]))?;
                        if self.overwrite == OverwriteMode::Skip {
                            extraction.unpack(path)?;
                        } else {
                            extraction.replacing_files().unpack(path)?;
                        }
                    } else {
                        compak::extract_archive(path, &extract_dir)?;
                    }
                }
                Err(_) => {
                    trace!(path = %output_path.display(),
                           "not an archive, installing as-is");
                }
            }
        }

        if let Some(stage) = replacement {
            if !elf && let Some(permissions) = stage.previous_permissions() {
                file.set_permissions(permissions)?;
            }
            stage.publish()?;
        }
        debug!(path = %output_path.display(), "download completed successfully");
        Ok(output_path)
    }

    /// Whether the file already at `path` is this download, finished: it
    /// matches the expected checksum, or, without one, the size the server
    /// reports. Existence alone proves nothing, since an interrupted download
    /// on a filesystem without xattrs leaves no resume state behind.
    fn is_complete(&self, path: &Path, head_size: Option<u64>) -> bool {
        if self.expected_checksum.is_some() {
            return self.verify_checksum(path).is_ok();
        }
        let remote_size =
            head_size.or_else(|| Http::head(&self.url).ok().as_ref().and_then(content_length));
        remote_size.is_some_and(|size| fs::metadata(path).is_ok_and(|meta| meta.len() == size))
    }

    fn verify_checksum(&self, path: &Path) -> Result<(), DownloadError> {
        let Some(ref expected) = self.expected_checksum else {
            return Ok(());
        };
        let actual = soar_utils::hash::calculate_checksum(path)
            .map_err(|e| DownloadError::Io(std::io::Error::other(e.to_string())))?;
        if actual.eq_ignore_ascii_case(expected) {
            Ok(())
        } else {
            Err(DownloadError::ChecksumMismatch {
                expected: expected.clone(),
                got: actual,
            })
        }
    }

    /// Streams the HTTP response body for this download's URL to standard output.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::path::PathBuf;
    ///
    /// // The function returns a PathBuf `"-"` to indicate stdout was used.
    /// let stdout_path = PathBuf::from("-");
    /// assert_eq!(stdout_path.to_str(), Some("-"));
    /// ```
    ///
    /// # Returns
    ///
    /// `PathBuf::from("-")` on success.
    fn download_to_stdout(&self) -> Result<PathBuf, DownloadError> {
        let resp = Http::fetch(&self.url, None, None, self.ghcr_blob)?;
        let mut stdout = std::io::stdout();
        let mut reader = resp.into_body().into_reader();

        std::io::copy(&mut reader, &mut stdout)?;
        stdout.flush()?;

        Ok(PathBuf::from("-"))
    }

    /// Download the HTTP response body into the given file path, using resume metadata when available and emitting progress events.
    ///
    /// When `resume_info` is provided the method asks for the bytes past the recorded offset. The download restarts from the
    /// beginning when the server answers with anything but a partial response starting at that offset, or rejects the range.
    /// Progress callbacks (if configured on `self`) are invoked with `Progress::Starting`, `Progress::Chunk`, and `Progress::Complete`.
    ///
    /// # Parameters
    ///
    /// - `path`: destination filesystem path to write the downloaded bytes to. If resuming, the file is opened for append; otherwise it is (re)created.
    /// - `resume_info`: optional resume metadata describing previously downloaded bytes and a prior `ETag`; when present the method will request a ranged response starting at `resume_info.downloaded`.
    ///
    /// # Returns
    ///
    /// The written file on successful completion, or `Err(DownloadError)` on IO, HTTP, or resume-state persistence failures.
    fn download_to_file(
        &self,
        path: &Path,
        resume_info: Option<ResumeInfo>,
        remote: Option<RemoteInfo>,
    ) -> Result<File, DownloadError> {
        if resume_info
            .as_ref()
            .is_some_and(|info| info.etag.as_deref().and_then(strong_etag).is_none())
        {
            warn!("resume has no strong ETag, restarting download");
            return self.download_to_file(path, None, remote);
        }

        // A segmented download continues segment by segment; its file is
        // pre-allocated, so appending to it as a single stream would splice
        // the ranges out of place.
        if let Some(info) = &resume_info
            && let Some(segments) = &info.segments
        {
            let Some(resumed) = segmented::plan_from_resume(info.total, segments) else {
                warn!("segmented resume plan is invalid, restarting download");
                return self.download_to_file(path, None, remote);
            };
            if self.connections == 1 {
                debug!("restarting segmented download in single-stream mode");
                return self.download_single(path, None);
            }
            let remote = remote.or_else(|| {
                Http::head(&self.url)
                    .ok()
                    .map(|resp| RemoteInfo::from_head(&resp))
            });
            let etag_changed = remote
                .as_ref()
                .and_then(|r| r.etag.as_deref())
                .is_some_and(|tag| Some(tag) != info.etag.as_deref());
            // A size the server just reported that disagrees with the state
            // means the resource changed since it was written; the offsets
            // no longer describe it and resuming would splice two versions.
            let size_changed = remote
                .as_ref()
                .and_then(|remote| remote.size)
                .is_some_and(|size| size != info.total);
            if !size_changed
                && !etag_changed
                && (resumed.current < info.total
                    || remote.as_ref().and_then(|r| r.etag.as_deref()) == info.etag.as_deref())
            {
                debug!(offset = resumed.current, "resuming segmented download");
                return self.download_segmented(
                    path,
                    info.total,
                    resumed.ranges,
                    resumed.written,
                    info.etag.as_deref(),
                );
            }
            warn!("remote resource changed or could not be verified, restarting download");
            return self.download_to_file(path, None, remote);
        }

        if resume_info.is_some() {
            return self.download_single(path, resume_info);
        }

        if self.connections > 1 {
            // The HEAD only picks a strategy, so a server that refuses it
            // still gets the download, in one stream. A HEAD that is silent
            // about ranges gets a one-byte range probe, since many servers
            // honor Range on GET without ever saying so on HEAD.
            let mut remote = match remote {
                Some(remote) => remote,
                None => {
                    match Http::head(&self.url) {
                        Ok(resp) => RemoteInfo::from_head(&resp),
                        Err(err) => {
                            debug!(%err, "size probe by HEAD failed, trying a range probe");
                            RemoteInfo::default()
                        }
                    }
                }
            };
            if (remote.size.is_none() || !remote.ranges_ok)
                && let Some(probed) = Http::probe_range(&self.url, self.ghcr_blob)
            {
                remote = probed;
            }
            if let Some(total) = remote.size
                && remote.ranges_ok
                && remote.etag.as_deref().and_then(strong_etag).is_some()
                && total >= segmented::MIN_SEGMENTED_TOTAL
            {
                let ranges = segmented::plan(total, self.connections);
                let written = vec![0; ranges.len()];
                return self.download_segmented(
                    path,
                    total,
                    ranges,
                    written,
                    remote.etag.as_deref(),
                );
            }
        }

        self.download_single(path, resume_info)
    }

    /// Fetches a range-capable server's file in parallel segments.
    ///
    /// The output is allocated to its full size up front and each segment is
    /// written at its own offset. The resume state is written before the first
    /// byte, since a half-filled allocation is indistinguishable by size from
    /// a finished download; a filesystem that cannot hold that state falls
    /// back to a single stream.
    fn download_segmented(
        &self,
        path: &Path,
        total: u64,
        ranges: Vec<(u64, u64)>,
        written: Vec<u64>,
        etag: Option<&str>,
    ) -> Result<File, DownloadError> {
        let current: u64 = written.iter().sum();
        let info = ResumeInfo {
            downloaded: current,
            total,
            etag: etag.map(String::from),
            last_modified: None,
            segments: Some(
                ranges
                    .iter()
                    .zip(&written)
                    .map(|(&(start, end), &written)| {
                        SegmentProgress {
                            start,
                            end,
                            written,
                        }
                    })
                    .collect(),
            ),
        };
        let file = if current == 0 {
            let file = open_untruncated(path)?;
            if let Err(err) = write_resume_file(&file, &info) {
                // Never truncate a file whose old offsets may still be stored.
                match resume_bytes(&file) {
                    Ok(None) => {}
                    Err(read_err) if read_err.kind() == std::io::ErrorKind::Unsupported => {}
                    _ => return Err(err.into()),
                }
                warn!(%err, "filesystem cannot store resume state, falling back to single stream");
                return self.download_single(path, None);
            }
            file.sync_all()?;
            file.set_len(0)?;
            file.set_len(total)?;
            file
        } else {
            let file = open_existing(path)?;
            if file.metadata()?.len() != total {
                warn!(path = %path.display(), "file size does not match the resource, restarting download");
                let ranges = segmented::plan(total, self.connections);
                let written = vec![0; ranges.len()];
                return self.download_segmented(path, total, ranges, written, etag);
            }
            file
        };

        let result = segmented::run(segmented::Job {
            url: &self.url,
            ghcr_blob: self.ghcr_blob,
            etag,
            path,
            file: &file,
            total,
            connections: self.connections,
            ranges,
            written,
            on_progress: self.on_progress.as_ref(),
        });

        match result {
            Ok(()) => {
                if let Some(ref cb) = self.on_progress {
                    cb(Progress::Chunk {
                        current: total,
                        total,
                    });
                    cb(Progress::Complete {
                        total,
                    });
                }
                Ok(file)
            }
            // The server turned out not to honor ranges after all; a single
            // stream needs none.
            Err(
                err @ DownloadError::RangeUnsupported {
                    ..
                },
            ) => {
                warn!(%err, "falling back to single stream");
                self.download_single(path, None)
            }
            Err(err) => Err(err),
        }
    }

    /// Streams one HTTP response body into the file at `path`, resuming from
    /// `resume_info` when it describes the same resource.
    fn download_single(
        &self,
        path: &Path,
        resume_info: Option<ResumeInfo>,
    ) -> Result<File, DownloadError> {
        let (resume_from, etag) = resume_info
            .as_ref()
            .map(|r| (Some(r.downloaded), r.etag.as_deref()))
            .unwrap_or((None, None));

        if let Some(offset) = resume_from {
            debug!(offset = offset, "attempting to resume download");
        }

        let resp = match Http::fetch(&self.url, resume_from, etag, self.ghcr_blob) {
            Err(DownloadError::HttpError {
                status: 416, ..
            }) if resume_from.is_some() => {
                warn!("server rejected the resume range, restarting download");
                return self.download_single(path, None);
            }
            resp => resp?,
        };

        let status = resp.status();
        trace!(status = status.as_u16(), "received HTTP response");

        if let Some(info) = &resume_info {
            if status != 206 {
                warn!(
                    "server doesn't support resume (status {}), restarting download",
                    status
                );
                return self.download_single(path, None);
            }
            if let Err(err) = check_partial_response(&resp, info) {
                warn!(%err, "partial response does not continue the file, restarting download");
                return self.download_single(path, None);
            }
        }

        let total = content_length(&resp).unwrap_or(0);
        let new_etag = resp
            .headers()
            .get(ETAG)
            .and_then(|h| h.to_str().ok())
            .map(String::from)
            .or_else(|| etag.map(String::from));
        trace!(total = total, etag = ?new_etag, "parsed response headers");

        if resume_from.is_none() && path.is_file() && read_usable_resume(path).is_some() {
            fs::remove_file(path)?;
        }

        let mut file = match open_output(path, resume_from) {
            Err(DownloadError::ResumeMismatch) => {
                warn!(path = %path.display(), "file shrank below its resume offset, restarting download");
                return self.download_single(path, None);
            }
            file => file?,
        };

        if let Some(ref cb) = self.on_progress {
            match resume_from {
                Some(current) => {
                    cb(Progress::Resuming {
                        current,
                        total,
                    })
                }
                None => {
                    cb(Progress::Starting {
                        total,
                    })
                }
            }
        }

        let mut reader = resp.into_body().into_reader();
        let mut buffer = vec![0u8; READ_BUFFER];
        let mut downloaded = resume_from.unwrap_or(0);
        let mut last_checkpoint = downloaded / (1024 * 1024);
        let checkpoint = |file: &File, downloaded| {
            let info = ResumeInfo {
                downloaded,
                total,
                etag: new_etag.clone(),
                last_modified: None,
                segments: None,
            };
            // The path may now name a different file. Mark only the one we wrote.
            if let Err(err) = write_resume_file(file, &info) {
                trace!(%err, "failed to save resume checkpoint");
            }
        };

        loop {
            let n = reader.read(&mut buffer).inspect_err(|_| {
                // Without a checkpoint even an automatic retry must treat
                // the first partial MiB as a user file under --skip-existing.
                if self.ghcr_blob && self.overwrite == OverwriteMode::Skip {
                    checkpoint(&file, downloaded);
                }
            })?;
            if n == 0 {
                break;
            }

            file.write_all(&buffer[..n])?;
            downloaded += n as u64;

            let completed_mib = downloaded / (1024 * 1024);
            if completed_mib > last_checkpoint {
                last_checkpoint = completed_mib;
                trace!(downloaded = downloaded, "saving resume checkpoint");
                checkpoint(&file, downloaded);
            }

            if let Some(ref cb) = self.on_progress {
                cb(Progress::Chunk {
                    current: downloaded,
                    total,
                });
            }
        }

        debug!(downloaded = downloaded, "download transfer completed");

        if let Some(ref cb) = self.on_progress {
            cb(Progress::Complete {
                total,
            });
        }

        Ok(file)
    }
}

/// The total size of the resource a response carries, from the total of its
/// `Content-Range` or else its `Content-Length`, where either says.
pub(crate) fn content_length(resp: &Response<Body>) -> Option<u64> {
    resp.headers()
        .get(CONTENT_RANGE)
        .and_then(|h| h.to_str().ok())
        .and_then(|range| range.rsplit_once('/').and_then(|(_, tot)| tot.parse().ok()))
        .or_else(|| {
            resp.headers()
                .get(CONTENT_LENGTH)
                .and_then(|h| h.to_str().ok())
                .and_then(|len| len.parse::<u64>().ok())
        })
}

/// Checks that a partial response picks up where `info` left off: it starts at
/// the recorded offset and, where both are known, describes a resource of the
/// recorded size.
pub(crate) fn check_partial_response(
    resp: &Response<Body>,
    info: &ResumeInfo,
) -> Result<(), DownloadError> {
    let range = resp
        .headers()
        .get(CONTENT_RANGE)
        .and_then(|h| h.to_str().ok())
        .and_then(|range| range.trim().strip_prefix("bytes "))
        .ok_or(DownloadError::ResumeMismatch)?;
    let (span, total) = range.split_once('/').ok_or(DownloadError::ResumeMismatch)?;
    let start = span
        .split_once('-')
        .and_then(|(start, _)| start.parse::<u64>().ok());
    let total = total.parse::<u64>().ok();

    let same_size = match total {
        Some(total) => info.total == 0 || info.total == total,
        None => true,
    };
    let same_etag = resp
        .headers()
        .get(ETAG)
        .and_then(|header| header.to_str().ok())
        .is_none_or(|tag| info.etag.as_deref() == Some(tag));
    if start == Some(info.downloaded) && same_size && same_etag {
        Ok(())
    } else {
        Err(DownloadError::ResumeMismatch)
    }
}

/// Prompts the user to confirm overwriting the specified path.
///
/// Reads a line from stdin after printing "Overwrite <path>? [y/N] " and interprets
/// a case-insensitive `"y"` or `"yes"` as confirmation.
///
/// # Returns
///
/// `true` if the user entered `"y"` or `"yes"` (case-insensitive), `false` otherwise.
pub(crate) fn prompt_overwrite(path: &Path) -> std::io::Result<bool> {
    let mut stdout = std::io::stdout();
    write!(stdout, "Overwrite {}? [y/N] ", path.display())?;
    stdout.flush()?;

    let mut line = String::new();
    std::io::stdin().read_line(&mut line)?;

    Ok(matches!(line.trim().to_lowercase().as_str(), "y" | "yes"))
}

/// The directory holding `output`. A bare file name has an empty parent,
/// which names no directory, so it maps to the current directory.
fn output_directory(output: &Path) -> PathBuf {
    output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
}

#[cfg(test)]
#[path = "download_tests.rs"]
mod tests;
