use serde::{Deserialize, Serialize};

/// Download progress events
///
/// `Preparing` is the wait on the remote: the request is out, but no byte has
/// arrived and the size is still unknown.
#[derive(Debug, Clone, Copy)]
pub enum Progress {
    Preparing,
    Starting { total: u64 },
    Resuming { current: u64, total: u64 },
    Chunk { current: u64, total: u64 },
    Complete { total: u64 },
    Error,
    Aborted,
    Recovered,
}

/// How to handle existing files
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverwriteMode {
    Skip,
    Force,
    Prompt,
}

/// Where one segment of a segmented download stands.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SegmentProgress {
    /// First byte of the segment, absolute in the file.
    pub start: u64,
    /// Last byte of the segment (inclusive), absolute in the file.
    pub end: u64,
    /// Bytes of this segment already on disk, counted from `start`.
    pub written: u64,
}

/// Resume information stored in xattrs
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResumeInfo {
    pub downloaded: u64,
    pub total: u64,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    /// Per-segment state of a segmented download. `None` for the
    /// single-stream layout, where `downloaded` is a prefix length.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub segments: Option<Vec<SegmentProgress>>,
}

#[cfg(test)]
#[path = "types_tests.rs"]
mod tests;
