use std::{
    collections::HashSet,
    fs::{File, Metadata, Permissions},
    io::{Read as _, Write as _},
    os::unix::fs::{MetadataExt as _, PermissionsExt as _},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    thread,
};

use percent_encoding::{AsciiSet, CONTROLS, utf8_percent_encode};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use soar_utils::fs::is_elf;
use tracing::{debug, trace, warn};
use ureq::http::header::{ACCEPT, ACCEPT_ENCODING, AUTHORIZATION, ETAG, IF_RANGE, RANGE};

use crate::{
    download::{Download, Transfer, Verification, check_partial_response, prompt_overwrite},
    error::DownloadError,
    filter::Filter,
    http::strong_etag,
    http_client::SHARED_AGENT,
    types::{OverwriteMode, Progress, ResumeInfo},
    utils::{open_existing, open_output},
    xattr::{read_resume, read_usable_resume, remove_resume, write_resume},
};

mod extraction;
use extraction::Extraction;

const DEFAULT_REGISTRY: &str = "ghcr.io";

/// Bytes a registry path segment cannot carry as they are. A tag or digest
/// read from a manifest or a reference is escaped so that it stays one
/// segment of the URL it is placed in.
const PATH_SEGMENT: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'%')
    .add(b'/')
    .add(b'<')
    .add(b'>')
    .add(b'?')
    .add(b'\\')
    .add(b'^')
    .add(b'`')
    .add(b'{')
    .add(b'|')
    .add(b'}');

/// The registry API URL for `kind` (`manifests` or `blobs`) of `reference` in
/// `package`, each segment of the package name and the reference escaped.
fn registry_url(api: &str, package: &str, kind: &str, reference: &str) -> String {
    let package = package
        .split('/')
        .map(|segment| utf8_percent_encode(segment, PATH_SEGMENT).to_string())
        .collect::<Vec<_>>()
        .join("/");
    format!(
        "{}/{package}/{kind}/{}",
        api.trim_end_matches('/'),
        utf8_percent_encode(reference, PATH_SEGMENT)
    )
}

#[derive(Debug, Clone)]
pub struct OciReference {
    pub registry: String,
    pub package: String,
    pub tag: String,
}

impl From<&str> for OciReference {
    /// Parses an OCI reference string into an `OciReference`.
    ///
    /// The first path component names the registry when it looks like a host,
    /// that is, it contains a `.` or a `:` or is `localhost`, as in
    /// `ghcr.io/org/repo` or `localhost:5000/repo`. Otherwise the registry is
    /// `ghcr.io` and the whole string is the package. After it:
    /// - `package@sha256:<digest>` uses the digest as `tag`.
    /// - `package:<tag>` uses the tag as `tag`, split at the last `:` after the last `/`.
    /// - Otherwise the full path is treated as `package` and `tag` is set to `"latest"`.
    ///
    /// # Examples
    ///
    /// ```
    /// use soar_dl::oci::OciReference;
    ///
    /// let r = OciReference::from("ghcr.io/org/repo@sha256:deadbeef");
    /// assert_eq!(r.registry, "ghcr.io");
    /// assert_eq!(r.package, "org/repo");
    /// assert_eq!(r.tag, "sha256:deadbeef");
    ///
    /// let r2 = OciReference::from("org/repo:1.2.3");
    /// assert_eq!(r2.registry, "ghcr.io");
    /// assert_eq!(r2.package, "org/repo");
    /// assert_eq!(r2.tag, "1.2.3");
    ///
    /// let r3 = OciReference::from("localhost:5000/repo");
    /// assert_eq!(r3.registry, "localhost:5000");
    /// assert_eq!(r3.package, "repo");
    /// assert_eq!(r3.tag, "latest");
    /// ```
    fn from(value: &str) -> Self {
        let (registry, path) = match value.split_once('/') {
            Some((host, path))
                if host.contains(['.', ':']) || host.eq_ignore_ascii_case("localhost") =>
            {
                (host, path)
            }
            _ => (DEFAULT_REGISTRY, value),
        };

        let (package, tag) = if let Some((package, digest)) = path.split_once('@') {
            (package, digest)
        } else {
            let name_start = path.rfind('/').map_or(0, |i| i + 1);
            match path[name_start..].rfind(':') {
                Some(i) => (&path[..name_start + i], &path[name_start + i + 1..]),
                None => (path, "latest"),
            }
        };

        Self {
            registry: registry.to_string(),
            package: package.to_string(),
            tag: tag.to_string(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct OciManifest {
    #[serde(rename = "mediaType")]
    pub media_type: String,
    pub config: OciConfig,
    pub layers: Vec<OciLayer>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OciConfig {
    #[serde(rename = "mediaType")]
    pub media_type: String,
    pub digest: String,
    pub size: u64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OciLayer {
    #[serde(rename = "mediaType")]
    pub media_type: String,
    pub digest: String,
    pub size: u64,
    #[serde(default)]
    pub annotations: std::collections::HashMap<String, String>,
}

impl OciLayer {
    /// Extracts the human-friendly title from the layer's annotations.
    ///
    /// Returns `Some(&str)` containing the value of the `"org.opencontainers.image.title"`
    /// annotation if present, or `None` if that annotation is absent.
    ///
    /// # Examples
    ///
    /// ```
    /// use std::collections::HashMap;
    /// use soar_dl::oci::OciLayer;
    ///
    /// let mut annotations = HashMap::new();
    /// annotations.insert(
    ///     "org.opencontainers.image.title".to_string(),
    ///     "example.txt".to_string(),
    /// );
    ///
    /// let layer = OciLayer {
    ///     media_type: String::new(),
    ///     digest: String::new(),
    ///     size: 0,
    ///     annotations,
    /// };
    ///
    /// assert_eq!(layer.title(), Some("example.txt"));
    /// ```
    pub fn title(&self) -> Option<&str> {
        self.annotations
            .get("org.opencontainers.image.title")
            .map(|s| s.as_str())
    }
}

/// Resolves an untrusted OCI layer title into a path confined to `output_dir`.
///
/// Only the final path component of the title is used, so titles such as
/// `../../etc/passwd`, `/etc/passwd`, or `..` cannot escape `output_dir`.
fn safe_layer_path(output_dir: &Path, title: &str) -> Result<PathBuf, DownloadError> {
    let name = Path::new(title).file_name().ok_or_else(|| {
        DownloadError::UnsafeLayerPath {
            title: title.to_string(),
        }
    })?;
    Ok(output_dir.join(name))
}

/// Whether a layer is already in place at `path`: a regular file of the
/// layer's size whose digest matches. A file that fails the digest is removed
/// so the layer is fetched again.
fn is_cached_layer(path: &Path, layer: &OciLayer) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() == layer.size)
        && verify_or_remove_layer(path, &layer.digest).is_ok()
}

/// Remove a bad download or cache entry only on a proven digest mismatch.
fn verify_or_remove_layer(path: &Path, digest: &str) -> Result<(), DownloadError> {
    let result = verify_layer_digest(path, digest);
    if matches!(result, Err(DownloadError::DigestMismatch { .. })) {
        std::fs::remove_file(path).ok();
    }
    result
}

/// Check an OCI digest without modifying the file.
fn verify_layer_digest(path: &Path, digest: &str) -> Result<(), DownloadError> {
    let expected = digest.strip_prefix("sha256:").unwrap_or(digest);

    let got = layer_hash(File::open(path)?)?;
    if got.eq_ignore_ascii_case(expected) {
        Ok(())
    } else {
        Err(DownloadError::DigestMismatch {
            expected: expected.to_string(),
            got,
        })
    }
}

fn layer_hash(mut file: impl std::io::Read) -> std::io::Result<String> {
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 8192];
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        hasher.update(&buffer[..n]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// Only a managed installation can discard an incomplete cache entry
/// without permission to overwrite a user-selected output.
#[derive(Clone, Copy)]
enum OutputPolicy {
    User(OverwriteMode),
    InstallCache,
}

/// Decide on all user files on the calling thread. A cache hit is read-only,
/// while an authorized replacement is staged beside the original.
enum LayerOutput {
    Reuse,
    Install,
    Stage(Option<Original>),
}

struct PlannedLayer<'a> {
    layer: &'a OciLayer,
    path: PathBuf,
    output: LayerOutput,
}

impl PlannedLayer<'_> {
    fn finish(self) -> Result<PathBuf, DownloadError> {
        // A previous layer or progress callback could have changed a file
        // that matched during preflight. Never remove a failed reuse.
        if matches!(self.output, LayerOutput::Reuse) {
            if !self.path.symlink_metadata()?.is_file() {
                return Err(std::io::Error::other(format!(
                    "{} is no longer a regular file",
                    self.path.display()
                ))
                .into());
            }
            verify_layer_digest(&self.path, &self.layer.digest)?;
        }
        Ok(self.path)
    }
}

impl OutputPolicy {
    fn layer(self, layer: &OciLayer, path: &Path) -> Result<LayerOutput, DownloadError> {
        let meta = match path.symlink_metadata() {
            Ok(meta) if meta.is_file() => meta,
            Ok(_) => {
                return Err(std::io::Error::other(format!(
                    "{} is not a regular file",
                    path.display()
                ))
                .into());
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok(match self {
                    Self::InstallCache => LayerOutput::Install,
                    Self::User(_) => LayerOutput::Stage(None),
                });
            }
            Err(e) => return Err(e.into()),
        };

        let Self::User(mode) = self else {
            return Ok(if is_cached_layer(path, layer) {
                LayerOutput::Reuse
            } else {
                LayerOutput::Install
            });
        };
        let checkpoint = read_resume(path).filter(|info| {
            mode != OverwriteMode::Force
                && info.segments.is_none()
                && info.total == layer.size
                && info.downloaded > 0
                && info.downloaded <= meta.len()
                && meta.len() < info.total
                && info
                    .etag
                    .as_ref()
                    .is_none_or(|tag| ureq::http::HeaderValue::from_str(tag).is_ok())
        });
        if mode != OverwriteMode::Force && checkpoint.is_none() {
            match verify_layer_digest(path, &layer.digest) {
                Ok(()) => return Ok(LayerOutput::Reuse),
                Err(DownloadError::DigestMismatch {
                    ..
                }) if mode == OverwriteMode::Prompt && prompt_overwrite(path)? => {}
                Err(err) => return Err(err),
            }
        }
        Ok(LayerOutput::Stage(Some(Original {
            identity: identity(&meta),
            len: meta.len(),
            mode: meta.permissions().mode() & 0o777,
            checkpoint,
        })))
    }
}

struct Original {
    identity: (u64, u64, i64, i64),
    len: u64,
    mode: u32,
    checkpoint: Option<ResumeInfo>,
}

fn identity(meta: &Metadata) -> (u64, u64, i64, i64) {
    (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec())
}

fn check_destination(path: &Path, previous: Option<&Original>) -> std::io::Result<()> {
    let current = match path.symlink_metadata() {
        Ok(meta) => Some(identity(&meta)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
        Err(err) => return Err(err),
    };
    if current != previous.map(|old| old.identity) {
        return Err(std::io::Error::other(format!(
            "{} changed during download",
            path.display()
        )));
    }
    Ok(())
}

/// Keep a private sibling with the original basename for format detection
/// and single-file extraction. Only publish an approved, verified replacement.
fn stage_layer(
    path: &Path,
    previous: Option<&Original>,
    extract: Option<&Extraction>,
    download: impl FnOnce(&Path) -> Result<(), DownloadError>,
) -> Result<(), DownloadError> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let dir = tempfile::Builder::new()
        .permissions(Permissions::from_mode(0o700))
        .tempdir_in(parent)?;
    let staged = tempfile::TempPath::try_from_path(
        dir.path()
            .join(path.file_name().ok_or(DownloadError::NoFilename)?),
    )?;
    if let Some(info) = previous.and_then(|old| old.checkpoint.as_ref())
        && info.etag.as_deref().and_then(strong_etag).is_some()
    {
        let mut prefix = File::open(path)?.take(info.downloaded);
        if std::io::copy(&mut prefix, &mut File::create_new(&staged)?)? != info.downloaded {
            return Err(DownloadError::ResumeMismatch);
        }
        write_resume(&staged, info)?;
    }
    let result = download(&staged);
    if let Err(err) = &result
        && (!err.is_transient()
            || previous.is_some_and(|old| old.checkpoint.is_none())
            || read_usable_resume(&staged).is_none())
    {
        return result;
    }
    // Checkpoints do not identify a blob. Even a verified full response
    // after a range restart may only extend, never replace, a partial file.
    if let Some(old) = previous
        && old.checkpoint.is_some()
        && (staged.metadata()?.len() <= old.len
            || layer_hash(File::open(path)?)? != layer_hash(File::open(&staged)?.take(old.len))?)
    {
        return result.and(Err(DownloadError::ResumeMismatch));
    }
    if result.is_ok()
        && let Some(extraction) = extract
    {
        check_destination(path, previous)?;
        extraction.unpack(&staged)?;
    }
    if let Some(old) = previous {
        // A partial ELF is still a checkpoint. Only completed ELF files
        // have an explicit executable mode from the download.
        if result.is_err() || !is_elf(&staged) {
            open_existing(&staged)?.set_permissions(Permissions::from_mode(old.mode))?;
        }
        check_destination(path, previous)?;
        staged.persist(path).map_err(|e| e.error)?;
    } else {
        staged.persist_noclobber(path).map_err(|e| e.error)?;
    }
    result
}

#[derive(Clone)]
pub struct OciDownload {
    reference: OciReference,
    api: String,
    filter: Filter,
    output: Option<String>,
    policy: OutputPolicy,
    extract: bool,
    extract_to: Option<PathBuf>,
    parallel: usize,
    connections: Option<usize>,
    on_progress: Option<Arc<dyn Fn(Progress) + Send + Sync>>,
}

impl OciDownload {
    /// Creates a new `OciDownload` for the given OCI reference using sensible defaults.
    ///
    /// Defaults:
    /// - `api` = the reference's registry, e.g. "https://ghcr.io/v2"
    /// - `filter` = `Filter::default()`
    /// - no output path (downloads to current working directory unless `output` is set)
    /// - `overwrite` = `OverwriteMode::Prompt`
    /// - `extract` = `false`
    /// - `parallel` = 1 (sequential downloads)
    /// - direct blob downloads use the default connection count from `Download`
    /// - no progress callback
    ///
    /// # Examples
    ///
    /// ```
    /// use soar_dl::oci::OciDownload;
    ///
    /// let dl = OciDownload::new("ghcr.io/myorg/myrepo:latest");
    /// // configure and run:
    /// // let result = dl.output("out").execute();
    /// ```
    pub fn new(reference: impl Into<OciReference>) -> Self {
        let reference = reference.into();
        Self {
            api: format!("https://{}/v2", reference.registry),
            reference,
            filter: Filter::default(),
            output: None,
            policy: OutputPolicy::User(OverwriteMode::Prompt),
            extract: false,
            extract_to: None,
            parallel: 1,
            connections: None,
            on_progress: None,
        }
    }

    /// Sets the base API URL used for manifest and blob requests and returns the downloader for chaining.
    ///
    /// # Examples
    ///
    /// ```
    /// use soar_dl::oci::OciDownload;
    ///
    /// let dl = OciDownload::new("ghcr.io/foo/bar:latest").api("https://ghcr.example.com/v2");
    /// ```
    pub fn api(mut self, api: impl Into<String>) -> Self {
        self.api = api.into();
        self
    }

    /// Sets the layer filter used to select which OCI image layers will be downloaded.
    ///
    /// The provided `filter` is applied when a manifest is inspected to decide which layers are included
    /// in the download operation. Returns the downloader with the filter updated for further chaining.
    ///
    /// # Examples
    ///
    /// ```
    /// use soar_dl::oci::OciDownload;
    /// use soar_dl::filter::Filter;
    ///
    /// let downloader = OciDownload::new("owner/repo:tag")
    ///     .filter(Filter::default())
    ///     .output("out/dir");
    /// ```
    pub fn filter(mut self, filter: Filter) -> Self {
        self.filter = filter;
        self
    }

    /// Sets the output directory path where downloaded files will be written.
    ///
    /// The provided path is stored and used as the destination for downloaded blobs and extracted contents.
    ///
    /// # Examples
    ///
    /// ```
    /// use soar_dl::oci::OciDownload;
    ///
    /// let dl = OciDownload::new("ghcr.io/org/repo:tag").output("downloads/");
    /// ```
    pub fn output(mut self, path: impl Into<String>) -> Self {
        self.output = Some(path.into());
        self
    }

    /// Sets how existing files are handled when writing downloads.
    ///
    /// Manifest layers with a matching digest are reused unless forced.
    /// Skipping or declining an unrelated file preserves it and reports a
    /// digest mismatch. Only a verified replacement takes its place.
    ///
    /// # Examples
    ///
    /// ```
    /// use soar_dl::oci::OciDownload;
    /// use soar_dl::types::OverwriteMode;
    ///
    /// let dl = OciDownload::new("ghcr.io/example/repo:tag").overwrite(OverwriteMode::Prompt);
    /// ```
    ///  Returns the modified downloader with the given overwrite mode.
    pub fn overwrite(mut self, mode: OverwriteMode) -> Self {
        self.policy = OutputPolicy::User(mode);
        self
    }

    /// Enable or disable extraction of downloaded layers.
    ///
    /// When `true`, downloaded archive layers will be extracted after download into the extraction
    /// destination (if set via `extract_to`) or into the configured output directory. When `false`,
    /// archives are left as downloaded.
    ///
    /// For user outputs, extraction may merge real directories. It fails
    /// rather than overwriting a file or occupying another layer's path,
    /// even under forced download. Choose a separate extraction directory
    /// when archive members have the same names as downloaded layers.
    ///
    /// # Examples
    ///
    /// ```
    /// use soar_dl::oci::OciDownload;
    ///
    /// let dl = OciDownload::new("ghcr.io/org/pkg:1.0")
    ///     .extract(true)
    ///     .extract_to("/tmp/out");
    /// ```
    pub fn extract(mut self, extract: bool) -> Self {
        self.extract = extract;
        self
    }

    /// Sets the destination directory for extracting downloaded archives.
    ///
    /// When extraction is enabled, extracted files will be written to this path instead of the download output directory.
    ///
    /// # Examples
    ///
    /// ```
    /// use soar_dl::oci::OciDownload;
    ///
    /// let downloader = OciDownload::new("ghcr.io/org/pkg:1.0")
    ///     .extract(true)
    ///     .extract_to("/tmp/extracted");
    /// ```
    pub fn extract_to(mut self, path: impl Into<PathBuf>) -> Self {
        self.extract_to = Some(path.into());
        self
    }

    /// Set the number of parallel download workers (at least 1).
    ///
    /// If `n` is less than 1, the value will be clamped to 1. Returns the updated downloader to allow chaining.
    ///
    /// # Examples
    ///
    /// ```
    /// use soar_dl::oci::OciDownload;
    ///
    /// let _ = OciDownload::new("owner/repo:tag").parallel(4);
    /// ```
    pub fn parallel(mut self, n: usize) -> Self {
        self.parallel = n.max(1);
        self
    }

    /// Sets the maximum connections for a direct digest blob download.
    ///
    /// Range-capable servers can use parallel segments. Zero is treated as one.
    /// Manifest layers use a separate single-stream downloader; use `parallel`
    /// to control how many layers can download concurrently.
    pub fn connections(mut self, connections: usize) -> Self {
        self.connections = Some(connections.max(1));
        self
    }

    /// Registers a progress callback to receive download `Progress` events.
    ///
    /// The provided callback will be invoked with progress updates (e.g., Starting, Chunk, Complete)
    /// from the download workers and must be thread-safe (`Send + Sync`) and `'static`.
    ///
    /// # Examples
    ///
    /// ```
    /// use soar_dl::oci::OciDownload;
    ///
    /// let downloader = OciDownload::new("ghcr.io/owner/repo:tag")
    ///     .progress(|progress| {
    ///         println!("progress: {:?}", progress);
    ///     });
    /// ```
    pub fn progress<F>(mut self, f: F) -> Self
    where
        F: Fn(Progress) + Send + Sync + 'static,
    {
        self.on_progress = Some(Arc::new(f));
        self
    }

    /// Download into a managed installation directory instead of a user
    /// output. This replaces any output and overwrite settings for this call.
    /// A valid blob is reused and a partial transfer with a checkpoint
    /// resumes. Without a checkpoint, a digest mismatch authorizes fetching
    /// a replacement. Never use this for user-selected files.
    ///
    /// The download path must be representable as UTF-8. Reject an empty
    /// or unrepresentable directory before creating it or contacting the registry.
    pub fn execute_for_install(mut self, directory: &Path) -> Result<Vec<PathBuf>, DownloadError> {
        let directory = directory
            .to_str()
            .filter(|dir| !dir.is_empty())
            .ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "expected a non-empty UTF-8 installation directory",
                )
            })?;
        std::fs::create_dir_all(directory)?;
        self.output = Some(directory.to_owned());
        self.policy = OutputPolicy::InstallCache;
        self.execute()
    }

    /// Downloads the OCI reference according to the configured options and returns the downloaded file paths.
    ///
    /// Attempts a direct blob download if the reference tag is a digest (e.g., `sha256:...`); otherwise it
    /// fetches the image manifest, selects layers whose titles match the configured filter, creates the
    /// output directory if provided, and downloads the selected layers.
    ///
    /// Emits `Progress::Starting` and `Progress::Complete` events via the registered progress callback when present.
    ///
    /// # Returns
    ///
    /// A `Vec<PathBuf>` containing the filesystem paths of the downloaded files on success. Returns a
    /// `DownloadError::LayerNotFound` if no manifest layers match the configured filter, or other
    /// `DownloadError` variants for network, IO, or extraction failures.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use std::path::PathBuf;
    /// # use soar_dl::oci::OciDownload;
    /// // Download layers from an OCI reference into "out" directory.
    /// let paths: Vec<PathBuf> = OciDownload::new("ghcr.io/owner/repo:latest")
    ///     .output("out")
    ///     .execute()
    ///     .unwrap();
    /// assert!(!paths.is_empty());
    /// ```
    pub fn execute(self) -> Result<Vec<PathBuf>, DownloadError> {
        debug!(
            registry = self.reference.registry,
            package = self.reference.package,
            tag = self.reference.tag,
            "starting OCI download"
        );

        if let Some(cb) = &self.on_progress {
            cb(Progress::Preparing);
        }

        if self.reference.tag.starts_with("sha256:") {
            trace!("tag is digest, downloading blob directly");
            return self.download_blob();
        }

        let manifest = self.fetch_manifest()?;

        let layers: Vec<_> = manifest
            .layers
            .iter()
            .filter(|layer| {
                layer
                    .title()
                    .map(|t| self.filter.matches(t))
                    .unwrap_or(false)
            })
            .collect();

        if layers.is_empty() {
            debug!("no matching layers found in manifest");
            return Err(DownloadError::LayerNotFound);
        }

        let total_size: u64 = layers.iter().map(|l| l.size).sum();
        debug!(
            layer_count = layers.len(),
            total_size = total_size,
            "downloading layers"
        );

        if let Some(cb) = &self.on_progress {
            cb(Progress::Starting {
                total: total_size,
            });
        }

        let output_dir = self
            .output
            .as_deref()
            .map(PathBuf::from)
            .unwrap_or_default();
        if !output_dir.as_os_str().is_empty() {
            std::fs::create_dir_all(&output_dir)?;
        }

        let paths = if self.parallel > 1 {
            self.download_layers_parallel(&layers, &output_dir)?
        } else {
            self.download_layers_sequential(&layers, &output_dir)?
        };

        if let Some(cb) = &self.on_progress {
            cb(Progress::Complete {
                total: total_size,
            });
        }

        Ok(paths)
    }

    fn plan_layers<'a>(
        &self,
        layers: &[&'a OciLayer],
        output_dir: &Path,
    ) -> Result<Vec<PlannedLayer<'a>>, DownloadError> {
        let mut seen = HashSet::new();
        let mut paths = Vec::new();
        for &layer in layers {
            let Some(title) = layer.title() else {
                continue;
            };
            let path = safe_layer_path(output_dir, title)?;
            if !seen.insert(path.clone()) {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::AlreadyExists,
                    format!("multiple OCI layers target {}", path.display()),
                )
                .into());
            }
            paths.push((layer, path));
        }
        // No workers can write files or compete for stdin while we ask.
        paths
            .into_iter()
            .map(|(layer, path)| {
                let output = self.policy.layer(layer, &path)?;
                Ok(PlannedLayer {
                    layer,
                    path,
                    output,
                })
            })
            .collect()
    }

    fn transfer_layer(
        &self,
        plan: &PlannedLayer<'_>,
        extract: Option<&Extraction>,
        downloaded: &AtomicU64,
        total_size: u64,
    ) -> Result<(), DownloadError> {
        let layer = plan.layer;
        let path = &plan.path;
        let download = |dest: &Path| -> Result<(), DownloadError> {
            download_layer_impl(
                &self.api,
                &self.reference,
                layer,
                dest,
                self.on_progress.as_ref(),
                downloaded,
                total_size,
            )
        };

        match &plan.output {
            LayerOutput::Reuse => {
                let current = downloaded.fetch_add(layer.size, Ordering::Relaxed) + layer.size;
                if let Some(cb) = &self.on_progress {
                    cb(Progress::Chunk {
                        current,
                        total: total_size,
                    });
                }
                Ok(())
            }
            LayerOutput::Install => {
                download(path)?;
                if let Some(extraction) = extract {
                    extraction.unpack(path)?;
                }
                Ok(())
            }
            LayerOutput::Stage(previous) => stage_layer(path, previous.as_ref(), extract, download),
        }
    }

    fn download_layers_sequential(
        &self,
        layers: &[&OciLayer],
        output_dir: &Path,
    ) -> Result<Vec<PathBuf>, DownloadError> {
        let downloaded = AtomicU64::new(0);
        let total_size = layers.iter().map(|l| l.size).sum();
        let plans = self.plan_layers(layers, output_dir)?;
        let extraction = Extraction::for_layers(self, &plans, output_dir)?;
        for plan in &plans {
            self.transfer_layer(plan, extraction.as_ref(), &downloaded, total_size)?;
        }
        plans.into_iter().map(PlannedLayer::finish).collect()
    }

    /// Download multiple OCI layers concurrently and return the downloaded file paths.
    ///
    /// This method downloads the provided layers using up to `self.parallel` worker threads,
    /// writes each layer into `output_dir` (using the layer title as filename), optionally
    /// extracts archives when extraction is enabled, and aggregates any errors that occur
    /// across worker threads into a single `DownloadError::Multiple`.
    ///
    /// - If a layer has no title, it is skipped.
    /// - On success, returns a `Vec<PathBuf>` containing the paths to successfully downloaded files.
    /// - Path and overwrite decisions are made before launching any worker.
    ///   Worker errors are collected into `DownloadError::Multiple`.
    ///
    /// # Parameters
    ///
    /// - `layers`: slice of layer references to download. Each layer's title is used as the filename.
    /// - `output_dir`: directory where downloaded files will be written.
    ///
    /// # Returns
    ///
    /// `Ok(Vec<PathBuf>)` with the paths of successfully downloaded files, or `Err(DownloadError::Multiple)`
    /// if one or more worker threads report errors.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use soar_dl::oci::OciDownload;
    ///
    /// let dl = OciDownload::new("ghcr.io/owner/repo:tag")
    ///     .output("out")
    ///     .parallel(4);
    /// let _ = dl.execute(); // invokes the parallel download path when appropriate
    /// ```
    pub fn download_layers_parallel(
        &self,
        layers: &[&OciLayer],
        output_dir: &Path,
    ) -> Result<Vec<PathBuf>, DownloadError> {
        let plans = self.plan_layers(layers, output_dir)?;
        let downloaded = &AtomicU64::new(0);
        let total_size = layers.iter().map(|l| l.size).sum();
        let extraction = Extraction::for_layers(self, &plans, output_dir)?;
        let extract = extraction.as_ref();
        let mut errors = Vec::new();
        thread::scope(|scope| {
            let handles: Vec<_> = plans
                .chunks(plans.len().div_ceil(self.parallel).max(1))
                .map(|chunk| {
                    scope.spawn(move || {
                        let mut failed = Vec::new();
                        for plan in chunk {
                            if let Err(err) =
                                self.transfer_layer(plan, extract, downloaded, total_size)
                            {
                                failed.push((
                                    format!("{}: {err}", plan.layer.title().unwrap_or_default()),
                                    err.is_transient(),
                                ));
                            }
                        }
                        failed
                    })
                })
                .collect();
            for handle in handles {
                match handle.join() {
                    Ok(failed) => errors.extend(failed),
                    Err(err) => errors.push((format!("Worker thread panicked: {err:?}"), false)),
                }
            }
        });
        if !errors.is_empty() {
            return Err(DownloadError::Multiple {
                errors: errors.iter().map(|(message, _)| message.clone()).collect(),
                transient: errors.iter().all(|(_, transient)| *transient),
            });
        }
        plans.into_iter().map(PlannedLayer::finish).collect()
    }

    /// Fetches the OCI/Docker manifest for the configured reference and returns it deserialized as an `OciManifest`.
    ///
    /// The request is made against the download instance's `api` base and the reference's `package`/`tag`. On
    /// non-success HTTP status codes this returns `DownloadError::HttpError`; if the response body cannot be
    /// parsed as a manifest JSON this returns `DownloadError::InvalidJson` naming why.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use soar_dl::oci::OciDownload;
    ///
    /// let dl = OciDownload::new("ghcr.io/example/repo:latest");
    /// let manifest = dl.fetch_manifest().unwrap();
    /// ```
    pub fn fetch_manifest(&self) -> Result<OciManifest, DownloadError> {
        let url = registry_url(
            &self.api,
            &self.reference.package,
            "manifests",
            &self.reference.tag,
        );
        debug!(url = url, "fetching OCI manifest");

        let mut resp = SHARED_AGENT
            .get(&url)
            .header(
                ACCEPT,
                "application/vnd.docker.distribution.manifest.v2+json, \
                application/vnd.docker.distribution.manifest.list.v2+json, \
                application/vnd.oci.image.manifest.v1+json, \
                application/vnd.oci.image.index.v1+json",
            )
            .header(AUTHORIZATION, "Bearer QQ==")
            .call()
            .map_err(|err| DownloadError::request(&url, err))?;

        trace!(
            status = resp.status().as_u16(),
            "manifest response received"
        );

        if !resp.status().is_success() {
            debug!(status = resp.status().as_u16(), "manifest fetch failed");
            return Err(DownloadError::HttpError {
                status: resp.status().as_u16(),
                url,
            });
        }

        let manifest: OciManifest = resp
            .body_mut()
            .read_json()
            .map_err(|err| DownloadError::json(&url, err))?;

        trace!(
            layers = manifest.layers.len(),
            media_type = manifest.media_type,
            "manifest parsed successfully"
        );

        Ok(manifest)
    }

    /// Downloads the single blob identified by the downloader's reference into the configured output location.
    ///
    /// Returns a path only after checking the digest. A skipped file or a
    /// declined overwrite leaves the existing file intact, even on a digest
    /// mismatch. A bad new download is removed. Output to stdout is rejected
    /// because it cannot be verified.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use soar_dl::oci::OciDownload;
    ///
    /// let dl = OciDownload::new("ghcr.io/org/package@sha256:deadbeef");
    /// let paths = dl.download_blob().unwrap();
    /// assert_eq!(paths.len(), 1);
    /// let downloaded = &paths[0];
    /// println!("Downloaded to: {:?}", downloaded);
    /// ```
    pub fn download_blob(&self) -> Result<Vec<PathBuf>, DownloadError> {
        let filename = self
            .reference
            .package
            .rsplit_once('/')
            .map(|(_, name)| name)
            .unwrap_or(&self.reference.tag);

        let output = match self.output.as_deref() {
            Some(dir) if matches!(self.policy, OutputPolicy::InstallCache) => {
                safe_layer_path(Path::new(dir), filename)?
            }
            Some(dir) if dir.ends_with('/') || Path::new(dir).is_dir() => {
                Path::new(dir).join(filename)
            }
            Some(path) => PathBuf::from(path),
            None => PathBuf::from(filename),
        };

        let url = registry_url(
            &self.api,
            &self.reference.package,
            "blobs",
            &self.reference.tag,
        );

        let dl = Download::new(url)
            .output(output.to_string_lossy())
            .overwrite(match self.policy {
                OutputPolicy::User(mode) => mode,
                OutputPolicy::InstallCache => OverwriteMode::Skip,
            })
            .ghcr_blob();

        let dl = if let Some(connections) = self.connections {
            dl.connections(connections)
        } else {
            dl
        };

        let dl = if let Some(ref cb) = self.on_progress {
            let cb = cb.clone();
            dl.progress(move |p| cb(p))
        } else {
            dl
        };

        let (path, transfer) = dl
            .clone()
            .execute_with_status(Verification::ExternalDigest)?;
        let path = match transfer {
            Transfer::Downloaded => path,
            Transfer::Skipped | Transfer::Declined => {
                match verify_layer_digest(&path, &self.reference.tag) {
                    Ok(()) => return Ok(vec![path]),
                    Err(DownloadError::DigestMismatch {
                        ..
                    }) if matches!(self.policy, OutputPolicy::InstallCache) => {
                        dl.overwrite(OverwriteMode::Force).execute()?
                    }
                    Err(err) => return Err(err),
                }
            }
        };
        verify_or_remove_layer(&path, &self.reference.tag)?;
        Ok(vec![path])
    }

    /// Downloads a single OCI layer blob to the given file path, advancing the
    /// cumulative `downloaded` byte counter by this layer's bytes and emitting
    /// progress events against it if configured.
    ///
    /// # Parameters
    ///
    /// - `layer`: The manifest layer to download.
    /// - `path`: Destination filesystem path for the downloaded blob.
    /// - `downloaded`: Cumulative byte counter for the batch the layer belongs to.
    ///
    /// # Returns
    ///
    /// `Ok(())` on success, or a `DownloadError` describing the failure.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// use std::path::Path;
    /// use soar_dl::oci::{OciDownload, OciLayer};
    ///
    /// let downloader = OciDownload::new("ghcr.io/owner/repo:tag");
    /// let layer = OciLayer {
    ///     media_type: "application/vnd.oci.image.layer.v1.tar".to_string(),
    ///     digest: "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa".to_string(),
    ///     size: 1024,
    ///     annotations: Default::default(),
    /// };
    /// let mut downloaded = 0u64;
    /// let dest = Path::new("/tmp/layer.tar");
    /// downloader.download_layer(&layer, dest, &mut downloaded, 1024).unwrap();
    /// assert!(downloaded > 0);
    /// ```
    pub fn download_layer(
        &self,
        layer: &OciLayer,
        path: &Path,
        downloaded: &mut u64,
        total_size: u64,
    ) -> Result<(), DownloadError> {
        let counter = AtomicU64::new(*downloaded);
        let plan = PlannedLayer {
            layer,
            path: path.to_path_buf(),
            output: self.policy.layer(layer, path)?,
        };
        let result = self.transfer_layer(&plan, None, &counter, total_size);
        *downloaded = counter.into_inner();
        result?;
        plan.finish().map(|_| ())
    }
}

/// Downloads a single OCI layer blob to the given file path with resume support, progress reporting, and post-download handling.
///
/// This function:
/// - Resumes partially downloaded blobs when usable resume metadata exists (uses Range and If-Range headers).
/// - Appends to the existing file when a partial response continuing it is returned, otherwise starts over.
/// - Periodically persists resume metadata while downloading (every 1 MiB).
/// - Advances `downloaded`, the counter shared by every layer of the batch, and reports it in `Progress::Chunk`.
/// - Marks the file executable (0o755) if it appears to be an ELF binary and removes any resume metadata on success.
///
/// Returns `Ok(())` on success or a `DownloadError` on failure.
fn download_layer_impl(
    api: &str,
    reference: &OciReference,
    layer: &OciLayer,
    path: &Path,
    on_progress: Option<&Arc<dyn Fn(Progress) + Send + Sync>>,
    downloaded: &AtomicU64,
    total_size: u64,
) -> Result<(), DownloadError> {
    let url = registry_url(api, &reference.package, "blobs", &layer.digest);

    trace!(
        digest = layer.digest,
        size = layer.size,
        path = %path.display(),
        "downloading layer"
    );

    let mut resume_info = read_usable_resume(path).filter(|info| {
        info.segments.is_none() && info.etag.as_deref().and_then(strong_etag).is_some()
    });
    let resp = loop {
        let mut req = SHARED_AGENT
            .get(&url)
            .header(AUTHORIZATION, "Bearer QQ==")
            .header(ACCEPT_ENCODING, "identity");
        if let Some(info) = &resume_info {
            trace!(
                resume_from = info.downloaded,
                "attempting to resume download"
            );
            req = req.header(RANGE, &format!("bytes={}-", info.downloaded));
            if let Some(tag) = info.etag.as_deref().and_then(strong_etag) {
                req = req.header(IF_RANGE, tag);
            }
        }

        let resp = match req.call() {
            Err(ureq::Error::StatusCode(416)) if resume_info.is_some() => {
                warn!(
                    digest = layer.digest,
                    "registry rejected the resume range, restarting"
                );
                resume_info = None;
                continue;
            }
            resp => resp.map_err(|err| DownloadError::request(&url, err))?,
        };

        if !resp.status().is_success() {
            debug!(
                status = resp.status().as_u16(),
                digest = layer.digest,
                "layer download failed"
            );
            return Err(DownloadError::HttpError {
                status: resp.status().as_u16(),
                url,
            });
        }

        match &resume_info {
            Some(info) if resp.status() != 206 || check_partial_response(&resp, info).is_err() => {
                debug!(
                    digest = layer.digest,
                    "response does not continue the file, restarting"
                );
                resume_info = None;
            }
            _ => break resp,
        }
    };

    let resume_from = resume_info.as_ref().map(|info| info.downloaded);
    if resume_from.is_none() {
        // Invalidate the old checkpoint before truncating or writing the file.
        remove_resume(path)?;
    }
    let mut file = open_output(path, resume_from)?;

    if let Some(resume_offset) = resume_from {
        let current = downloaded.fetch_add(resume_offset, Ordering::Relaxed) + resume_offset;
        if let Some(cb) = on_progress {
            cb(Progress::Resuming {
                current,
                total: total_size,
            });
        }
    }

    let new_etag = resp
        .headers()
        .get(ETAG)
        .and_then(|h| h.to_str().ok())
        .map(String::from)
        .or_else(|| resume_info.as_ref().and_then(|info| info.etag.clone()));
    let mut reader = resp.into_body().into_reader();
    let mut buffer = [0u8; 8192];
    let mut layer_downloaded = resume_from.unwrap_or(0);
    let mut last_checkpoint = layer_downloaded / (1024 * 1024);

    loop {
        let n = reader.read(&mut buffer)?;
        if n == 0 {
            break;
        }

        file.write_all(&buffer[..n])?;
        layer_downloaded += n as u64;

        let current = downloaded.fetch_add(n as u64, Ordering::Relaxed) + n as u64;

        let checkpoint = layer_downloaded / (1024 * 1024);
        if checkpoint > last_checkpoint {
            last_checkpoint = checkpoint;
            if let Err(err) = write_resume(
                path,
                &ResumeInfo {
                    downloaded: layer_downloaded,
                    total: layer.size,
                    etag: new_etag.clone(),
                    last_modified: None,
                    segments: None,
                },
            ) {
                trace!(%err, "failed to save resume checkpoint");
            }
        }

        if let Some(cb) = on_progress {
            cb(Progress::Chunk {
                current,
                total: total_size,
            });
        }
    }

    verify_or_remove_layer(path, &layer.digest)?;

    if is_elf(path) {
        trace!(path = %path.display(), "setting executable permissions on ELF binary");
        file.set_permissions(Permissions::from_mode(0o755))?;
    }

    if let Err(err) = remove_resume(path) {
        warn!(path = %path.display(), %err, "failed to clear resume state");
    }
    trace!(
        path = %path.display(),
        bytes = layer_downloaded,
        "layer download complete"
    );
    Ok(())
}

#[cfg(test)]
#[path = "oci_tests.rs"]
mod tests;
