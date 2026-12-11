use miette::Diagnostic;
use thiserror::Error;

#[derive(Error, Diagnostic, Debug)]
pub enum DownloadError {
    #[error("Invalid URL: {url}")]
    #[diagnostic(code(soar_dl::invalid_url))]
    InvalidUrl {
        url: String,
        #[source]
        source: url::ParseError,
    },

    #[error(transparent)]
    #[diagnostic(code(soar_dl::extract_error))]
    ExtractError(#[from] compak::error::ArchiveError),

    #[error("{}", describe_request_error(err, url))]
    #[diagnostic(
        code(soar_dl::network),
        help("Check your internet connection or try again later")
    )]
    Network { url: String, err: Box<ureq::Error> },

    #[error("HTTP {status}: {url}")]
    #[diagnostic(code(soar_dl::http_error))]
    HttpError { status: u16, url: String },

    /// The server requested a cooldown that this download could not honor.
    /// Callers must not automatically retry without honoring the delay.
    #[error(
        "HTTP {status}: {url}: server requested a retry after {delay:?}; automatic retry stopped"
    )]
    #[diagnostic(code(soar_dl::retry_after))]
    RetryAfter {
        status: u16,
        url: String,
        delay: std::time::Duration,
    },

    #[error(transparent)]
    #[diagnostic(code(soar_dl::io))]
    Io(#[from] std::io::Error),

    #[error("No matching assets found")]
    #[diagnostic(
        code(soar_dl::no_match),
        help("Available assets:\n{}", .available.join("\n"))
    )]
    NoMatch { available: Vec<String> },

    #[error("Layer not found")]
    #[diagnostic(code(soar_dl::layer_not_found))]
    LayerNotFound,

    #[error("Unsafe layer path in manifest: {title}")]
    #[diagnostic(code(soar_dl::unsafe_layer_path))]
    UnsafeLayerPath { title: String },

    #[error("Checksum mismatch: expected {expected}, got {got}")]
    #[diagnostic(code(soar_dl::checksum_mismatch))]
    ChecksumMismatch { expected: String, got: String },

    #[error("Digest mismatch: expected {expected}, got {got}")]
    #[diagnostic(code(soar_dl::digest_mismatch))]
    DigestMismatch { expected: String, got: String },

    #[error("Invalid response from server")]
    #[diagnostic(code(soar_dl::invalid_response))]
    InvalidResponse,

    #[error("Invalid JSON from {url}: {reason}")]
    #[diagnostic(code(soar_dl::invalid_json))]
    InvalidJson { url: String, reason: String },

    #[error("No release found{}", .tag.as_deref().map(|t| format!(" for tag {t}")).unwrap_or_default())]
    #[diagnostic(
        code(soar_dl::release_not_found),
        help("Check the project name, or omit the tag to take the latest release")
    )]
    ReleaseNotFound { tag: Option<String> },

    #[error("File name could not be determined")]
    #[diagnostic(
        code(soar_dl::no_filename),
        help("Try specifying an output path explicitly")
    )]
    NoFilename,

    #[error("A checksum cannot be verified on output streamed to stdout")]
    #[diagnostic(
        code(soar_dl::checksum_on_stdout),
        help("Download to a file to have it verified")
    )]
    ChecksumOnStdout,

    #[error("Resume metadata mismatch")]
    #[diagnostic(code(soar_dl::resume_mismatch))]
    ResumeMismatch,

    #[error("Server does not support segmented downloads: {url}")]
    #[diagnostic(code(soar_dl::range_unsupported))]
    RangeUnsupported { url: String },

    /// Several downloads failed. `transient` holds when every one of them
    /// failed in a way a retry may get past.
    #[error("{}", .errors.join("; "))]
    #[diagnostic(code(soar_dl::multiple_errors))]
    Multiple {
        errors: Vec<String>,
        transient: bool,
    },

    #[error("{0}")]
    #[diagnostic(
        code(soar_dl::forge_request),
        help("Check your internet connection or try again later")
    )]
    ForgeRequest(String),

    #[error("zsync: {0}")]
    #[diagnostic(
        code(soar_dl::zsync),
        help("The publisher's zsync feed may be stale; a plain download still works")
    )]
    Zsync(String),
}

pub type Result<T> = miette::Result<T>;

impl DownloadError {
    /// A request to `url` that failed, as either the status the server refused
    /// it with or the network error that kept any response from coming back.
    pub fn request(url: &str, err: ureq::Error) -> Self {
        match err {
            ureq::Error::StatusCode(status) => {
                Self::HttpError {
                    status,
                    url: url.to_string(),
                }
            }
            err => {
                Self::Network {
                    url: url.to_string(),
                    err: Box::new(err),
                }
            }
        }
    }

    /// A response body from `url` that did not parse as the JSON expected.
    pub fn json(url: &str, err: impl std::fmt::Display) -> Self {
        Self::InvalidJson {
            url: url.to_string(),
            reason: err.to_string(),
        }
    }

    /// Whether trying the same request again later may succeed: the network
    /// failed, before or during the transfer, the server asked to be given
    /// time, or it failed on its side.
    ///
    /// A body read that fails surfaces as `Io`. ureq hands its own errors
    /// there wrapped in an `io::Error`, the stall timeout among them, so a
    /// wrapped ureq error counts as a network failure. `RetryAfter` is not
    /// transient for automatic retries because its cooldown remains outstanding.
    pub fn is_transient(&self) -> bool {
        match self {
            Self::Network {
                ..
            } => true,
            Self::HttpError {
                status, ..
            } => *status == 429 || *status >= 500,
            Self::Io(err) => {
                err.get_ref().is_some_and(|inner| inner.is::<ureq::Error>())
                    || matches!(
                        err.kind(),
                        std::io::ErrorKind::TimedOut
                            | std::io::ErrorKind::ConnectionReset
                            | std::io::ErrorKind::ConnectionAborted
                            | std::io::ErrorKind::UnexpectedEof
                            | std::io::ErrorKind::BrokenPipe
                    )
            }
            Self::Multiple {
                transient, ..
            } => *transient,
            // Retrying cannot help: the server ignored the range, so the
            // caller falls back to a single-stream download instead.
            Self::RangeUnsupported {
                ..
            } => false,
            _ => false,
        }
    }
}

/// Describes a failed request, naming the host when the failure was a DNS
/// lookup, since the host a request goes to is rarely the one users test by
/// hand.
pub fn describe_request_error(err: &ureq::Error, url: &str) -> String {
    let reason = match err {
        ureq::Error::HostNotFound => "no address found".to_string(),
        ureq::Error::Io(e) => {
            match e
                .to_string()
                .strip_prefix("failed to lookup address information: ")
            {
                Some(reason) => reason.to_string(),
                None => return err.to_string(),
            }
        }
        _ => return err.to_string(),
    };

    let host = url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .unwrap_or_else(|| url.to_string());

    format!("could not resolve {host} ({reason}); check your DNS settings")
}

impl From<releasekit::Error> for DownloadError {
    /// A forge error reported as the download error closest to it.
    ///
    /// The status of a refused request is what tells a rate limit apart from a
    /// project that does not exist, so it is kept rather than flattened into a
    /// message.
    fn from(err: releasekit::Error) -> Self {
        match err {
            releasekit::Error::Http {
                status,
                url,
            } => {
                Self::HttpError {
                    status,
                    url,
                }
            }
            other => Self::ForgeRequest(other.to_string()),
        }
    }
}

#[cfg(test)]
#[path = "error_tests.rs"]
mod tests;
