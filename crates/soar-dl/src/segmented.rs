//! Segmented, multi-connection downloads.
//!
//! A file the server serves in byte ranges is cut into chunks smaller than a
//! connection's share and fetched in parallel, each written at its offset in
//! the output file. Where one connection is throttled well below the path's
//! capacity, several in parallel add up; where connections run at uneven
//! speeds, the queue keeps every worker fed so a fast one picks up a slow
//! one's share instead of the whole download waiting on it.

use std::{
    fs::File,
    io::Read as _,
    os::unix::fs::FileExt as _,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime},
};

use tracing::{debug, trace};

use crate::{
    error::DownloadError,
    http::Http,
    types::{Progress, ResumeInfo, SegmentProgress},
    xattr::write_resume_file,
};

/// The smallest chunk a download is cut into. Below this, another connection
/// adds handshake overhead without adding throughput.
pub(crate) const MIN_SEGMENT_SIZE: u64 = 4 * 1024 * 1024;

/// A file smaller than this is never segmented, whatever the connection count
/// allows.
pub(crate) const MIN_SEGMENTED_TOTAL: u64 = 2 * MIN_SEGMENT_SIZE;

/// Chunks queued per connection. More chunks than workers keeps a worker
/// whose chunk ran out from going idle while others still have work.
const CHUNKS_PER_CONNECTION: usize = 4;

/// Upper bound on chunks per download, keeping the resume state small.
const MAX_CHUNKS: usize = 128;

/// Bytes one worker reads from the network before writing them out.
const CHUNK_BUFFER: usize = 256 * 1024;

/// Aggregate bytes between two resume checkpoints and progress reports.
const REPORT_INTERVAL: u64 = 1024 * 1024;

/// Consecutive attempts without progress before the download gives up and
/// leaves its resume state for the next run.
const MAX_ATTEMPTS: u32 = 3;

/// A chunk also has a total failure limit, even when every attempt writes bytes.
const MAX_CHUNK_FAILURES: u32 = 32;

const RETRY_BASE_DELAY: Duration = Duration::from_millis(100);
const RETRY_MAX_DELAY: Duration = Duration::from_secs(2);
const MAX_RETRY_AFTER: Duration = Duration::from_secs(60);

struct AttemptError {
    error: DownloadError,
    retry_after: Option<Duration>,
}

impl From<DownloadError> for AttemptError {
    fn from(error: DownloadError) -> Self {
        Self {
            error,
            retry_after: None,
        }
    }
}

impl From<std::io::Error> for AttemptError {
    fn from(error: std::io::Error) -> Self {
        DownloadError::Io(error).into()
    }
}

fn retry_after(value: &str, now: SystemTime) -> Option<Duration> {
    let value = value.trim();
    if !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) {
        return Some(Duration::from_secs(value.parse().unwrap_or(u64::MAX)));
    }
    httpdate::parse_http_date(value)
        .ok()
        .map(|date| date.duration_since(now).unwrap_or_default())
}

/// Cuts `total` bytes into contiguous, inclusive chunks: a queue of
/// [`CHUNKS_PER_CONNECTION`] per connection, capped by the per-chunk minimum
/// and [`MAX_CHUNKS`]. The last chunk absorbs the remainder.
pub(crate) fn plan(total: u64, connections: usize) -> Vec<(u64, u64)> {
    if total == 0 {
        return Vec::new();
    }
    let max_chunks = (total / MIN_SEGMENT_SIZE).max(1).min(MAX_CHUNKS as u64) as usize;
    let parts = connections
        .max(1)
        .saturating_mul(CHUNKS_PER_CONNECTION)
        .min(max_chunks)
        .min(MAX_CHUNKS);
    let chunk = total / parts as u64;
    let mut ranges = Vec::with_capacity(parts);
    let mut start = 0;
    for i in 0..parts {
        let len = if i == parts - 1 { total - start } else { chunk };
        ranges.push((start, start + len - 1));
        start += len;
    }
    ranges
}

/// The chunk plan and progress a usable resume xattr carries.
pub(crate) struct ResumedSegments {
    /// Inclusive byte range of every chunk.
    pub ranges: Vec<(u64, u64)>,
    /// Bytes of each chunk already on disk.
    pub written: Vec<u64>,
    /// Bytes on disk across all chunks.
    pub current: u64,
}

/// Validates the chunk state a resume xattr carries against the resource it
/// describes. `None` when the state cannot describe this resource.
pub(crate) fn plan_from_resume(
    total: u64,
    segments: &[SegmentProgress],
) -> Option<ResumedSegments> {
    if segments.is_empty() {
        return None;
    }
    let mut resumed = ResumedSegments {
        ranges: Vec::with_capacity(segments.len()),
        written: Vec::with_capacity(segments.len()),
        current: 0,
    };
    // The chunks must tile the resource exactly: sorted, contiguous from
    // zero, through the last byte. Anything else would leave holes that no
    // request ever fills while the download still reports success.
    let mut expected_start = 0;
    for seg in segments {
        if seg.start != expected_start || seg.end < seg.start || seg.end >= total {
            return None;
        }
        if seg.written > seg.end - seg.start + 1 {
            return None;
        }
        resumed.ranges.push((seg.start, seg.end));
        resumed.written.push(seg.written);
        resumed.current += seg.written;
        expected_start = seg.end + 1;
    }
    if expected_start != total {
        return None;
    }
    Some(resumed)
}

/// One segmented transfer over an open, pre-allocated output file.
pub(crate) struct Job<'a> {
    pub url: &'a str,
    pub ghcr_blob: bool,
    pub etag: Option<&'a str>,
    pub path: &'a Path,
    pub file: &'a File,
    pub total: u64,
    /// How many workers to run; each pulls chunks from the shared queue.
    pub connections: usize,
    /// Inclusive byte range per chunk.
    pub ranges: Vec<(u64, u64)>,
    /// Bytes of each chunk already on disk, from a resume state.
    pub written: Vec<u64>,
    pub on_progress: Option<&'a Arc<dyn Fn(Progress) + Send + Sync>>,
}

enum Outcome {
    Done,
    Cancelled,
    Failed(DownloadError),
}

struct Shared {
    cancel: AtomicBool,
    retry_deadline: Mutex<Option<Instant>>,
    /// Bytes written across all chunks.
    aggregate: AtomicU64,
    /// The aggregate the last checkpoint and progress report carried.
    reported: Mutex<u64>,
    /// Bytes written per chunk, counted from the chunk's start.
    chunk_written: Box<[AtomicU64]>,
    /// The full chunk plan, for resume checkpoints.
    ranges: Arc<Vec<(u64, u64)>>,
    /// The next chunk index a free worker may claim.
    cursor: AtomicUsize,
    /// Chunks an interrupted run left half-written. A worker finishes one of
    /// these before reaching for the queue, so the bytes already on disk for
    /// it are kept rather than refetched.
    partial: Mutex<Vec<usize>>,
    /// One slot per chunk: a worker claimed it and no other may.
    claimed: Mutex<Vec<bool>>,
}

impl Shared {
    fn chunk(&self, index: usize) -> (u64, u64, u64) {
        let (start, end) = self.ranges[index];
        (
            start,
            end,
            self.chunk_written[index].load(Ordering::Relaxed),
        )
    }

    /// Marks a chunk as this worker's, unless another worker already has it.
    fn claim(&self, index: usize) -> bool {
        let mut claimed = self.claimed.lock().unwrap();
        if claimed[index] {
            return false;
        }
        claimed[index] = true;
        true
    }
}

/// Runs the chunk workers to completion.
///
/// Workers share the output file, each writing only inside chunks it claimed
/// from the queue. One worker's failure cancels the rest; a server that
/// ignores a range request surfaces as [`DownloadError::RangeUnsupported`] so
/// the caller can fall back to a single stream.
pub(crate) fn run(job: Job) -> Result<(), DownloadError> {
    let initial: u64 = job.written.iter().sum();
    let ranges = Arc::new(job.ranges.clone());
    let partial = (0..job.ranges.len())
        .filter(|&i| {
            let (start, end) = job.ranges[i];
            let written = job.written[i];
            written > 0 && written < end - start + 1
        })
        .collect();
    let shared = Arc::new(Shared {
        cancel: AtomicBool::new(false),
        retry_deadline: Mutex::new(None),
        aggregate: AtomicU64::new(initial),
        reported: Mutex::new(initial),
        chunk_written: job
            .written
            .iter()
            .map(|w| AtomicU64::new(*w))
            .collect::<Vec<_>>()
            .into_boxed_slice(),
        ranges: ranges.clone(),
        cursor: AtomicUsize::new(0),
        partial: Mutex::new(partial),
        claimed: Mutex::new(vec![false; job.ranges.len()]),
    });

    if let Some(cb) = job.on_progress {
        if initial > 0 {
            cb(Progress::Resuming {
                current: initial,
                total: job.total,
            });
        } else {
            cb(Progress::Starting {
                total: job.total,
            });
        }
    }

    debug!(
        workers = job.connections.min(job.ranges.len()).max(1),
        chunks = job.ranges.len(),
        total = job.total,
        "segmented download starting"
    );

    let workers = job.connections.min(job.ranges.len()).max(1);
    let mut outcomes = Vec::with_capacity(workers);

    thread::scope(|scope| {
        let mut handles = Vec::with_capacity(workers);
        for _ in 0..workers {
            let worker = Worker {
                shared: shared.clone(),
                url: job.url,
                ghcr_blob: job.ghcr_blob,
                etag: job.etag,
                path: job.path,
                total: job.total,
                file: job.file,
                progress: job.on_progress.cloned(),
            };
            handles.push(scope.spawn(move || worker.run()));
        }

        for handle in handles {
            match handle.join() {
                Ok(outcome) => outcomes.push(outcome),
                Err(_) => {
                    outcomes.push(Outcome::Failed(DownloadError::Io(std::io::Error::other(
                        "chunk worker panicked",
                    ))))
                }
            }
        }
    });

    if let Some(index) = outcomes
        .iter()
        .position(|outcome| matches!(outcome, Outcome::Failed(DownloadError::RetryAfter { .. })))
        && let Outcome::Failed(err) = outcomes.swap_remove(index)
    {
        return Err(err);
    }

    // A server that ignored one range request is treated as ignoring them all;
    // the caller falls back to a single stream, which needs no ranges.
    if let Some(url) = outcomes.iter().find_map(|outcome| {
        match outcome {
            Outcome::Failed(DownloadError::RangeUnsupported {
                url,
            }) => Some(url.clone()),
            _ => None,
        }
    }) {
        return Err(DownloadError::RangeUnsupported {
            url,
        });
    }

    for outcome in outcomes {
        match outcome {
            Outcome::Done | Outcome::Cancelled => {}
            Outcome::Failed(err) => return Err(err),
        }
    }

    Ok(())
}

struct Worker<'a> {
    shared: Arc<Shared>,
    url: &'a str,
    ghcr_blob: bool,
    etag: Option<&'a str>,
    path: &'a Path,
    total: u64,
    file: &'a File,
    progress: Option<Arc<dyn Fn(Progress) + Send + Sync>>,
}

impl Worker<'_> {
    fn run(self) -> Outcome {
        let mut worker = self;
        loop {
            if worker.shared.cancel.load(Ordering::Relaxed) {
                return Outcome::Cancelled;
            }
            match worker.next_chunk() {
                None => return Outcome::Done,
                Some((index, start, end, written)) => {
                    if let Err(err) = worker.download_chunk(index, start, end, written) {
                        // Cancellation is fallout from another worker's
                        // failure; that worker's error is the one worth
                        // reporting.
                        if worker.shared.cancel.load(Ordering::Relaxed)
                            && !matches!(err, DownloadError::RetryAfter { .. })
                        {
                            return Outcome::Cancelled;
                        }
                        worker.shared.cancel.store(true, Ordering::Relaxed);
                        return Outcome::Failed(err);
                    }
                }
            }
        }
    }

    /// Claims this worker's next chunk: half-written ones first, then the
    /// queue, skipping chunks a previous run already completed or another
    /// worker owns. `None` when no work is left.
    fn next_chunk(&self) -> Option<(usize, u64, u64, u64)> {
        let mut partial = self.shared.partial.lock().unwrap();
        while let Some(index) = partial.pop() {
            let (start, end, written) = self.shared.chunk(index);
            if written < end - start + 1 && self.shared.claim(index) {
                return Some((index, start, end, written));
            }
        }
        drop(partial);
        loop {
            let index = self.shared.cursor.fetch_add(1, Ordering::Relaxed);
            if index >= self.shared.ranges.len() {
                return None;
            }
            let (start, end, written) = self.shared.chunk(index);
            if written == end - start + 1 {
                continue;
            }
            if self.shared.claim(index) {
                return Some((index, start, end, written));
            }
        }
    }

    fn download_chunk(
        &mut self,
        index: usize,
        start: u64,
        end: u64,
        written: u64,
    ) -> Result<(), DownloadError> {
        let mut attempts = 0;
        let mut failures = 0;
        let mut cursor = start + written;
        loop {
            if cursor > end {
                return Ok(());
            }
            if !self.wait_for_shared_retry() {
                return Ok(());
            }
            attempts += 1;
            let previous_cursor = cursor;
            match self.fetch_and_write(index, start, end, &mut cursor) {
                Ok(()) => continue,
                Err(attempt_error) => {
                    let AttemptError {
                        error: err,
                        retry_after,
                    } = attempt_error;
                    failures += 1;
                    if cursor > previous_cursor {
                        attempts = 0;
                    }
                    let can_retry = err.is_transient()
                        && attempts < MAX_ATTEMPTS
                        && failures < MAX_CHUNK_FAILURES
                        && !self.shared.cancel.load(Ordering::Relaxed);
                    if let (
                        DownloadError::HttpError {
                            status,
                            url,
                        },
                        Some(delay),
                    ) = (&err, retry_after)
                        && !delay.is_zero()
                    {
                        if delay > MAX_RETRY_AFTER || !can_retry {
                            return Err(DownloadError::RetryAfter {
                                status: *status,
                                url: url.clone(),
                                delay,
                            });
                        }
                        let deadline = Instant::now() + delay;
                        let mut shared = self.shared.retry_deadline.lock().unwrap();
                        *shared = Some(shared.map_or(deadline, |current| current.max(deadline)));
                    }
                    if can_retry {
                        let delay = RETRY_BASE_DELAY
                            .saturating_mul(1 << attempts.saturating_sub(1))
                            .min(RETRY_MAX_DELAY)
                            .max(retry_after.unwrap_or_default());
                        debug!(chunk = index, failures, ?delay, %err, "chunk failed, retrying");
                        if !self.wait_for_retry(delay) {
                            if let (
                                DownloadError::HttpError {
                                    status,
                                    url,
                                },
                                Some(delay),
                            ) = (&err, retry_after)
                                && !delay.is_zero()
                            {
                                return Err(DownloadError::RetryAfter {
                                    status: *status,
                                    url: url.clone(),
                                    delay,
                                });
                            }
                            return Err(err);
                        }
                        continue;
                    }
                    return Err(err);
                }
            }
        }
    }

    fn wait_for_shared_retry(&self) -> bool {
        loop {
            let deadline = *self.shared.retry_deadline.lock().unwrap();
            match deadline {
                Some(deadline) if deadline > Instant::now() => {
                    if !self.wait_for_retry(deadline.saturating_duration_since(Instant::now())) {
                        return false;
                    }
                }
                _ => return !self.shared.cancel.load(Ordering::Relaxed),
            }
        }
    }

    fn wait_for_retry(&self, delay: Duration) -> bool {
        let deadline = Instant::now() + delay;
        loop {
            if self.shared.cancel.load(Ordering::Relaxed) {
                return false;
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return true;
            }
            thread::sleep(remaining.min(Duration::from_millis(50)));
        }
    }

    fn fetch_and_write(
        &mut self,
        index: usize,
        start: u64,
        end: u64,
        cursor: &mut u64,
    ) -> Result<(), AttemptError> {
        let resp = Http::fetch_range(self.url, *cursor, end, self.etag, self.ghcr_blob).map_err(
            |err| {
                match err {
                    DownloadError::HttpError {
                        status: 416, ..
                    } => {
                        DownloadError::RangeUnsupported {
                            url: self.url.to_string(),
                        }
                    }
                    err => err,
                }
            },
        )?;

        if resp.status() != 206 {
            let status = resp.status().as_u16();
            if status == 200 || status == 416 {
                trace!(url = self.url, "server ignored the range request");
                return Err(DownloadError::RangeUnsupported {
                    url: self.url.to_string(),
                }
                .into());
            }
            let retry_after = resp
                .headers()
                .get(ureq::http::header::RETRY_AFTER)
                .and_then(|value| value.to_str().ok())
                .and_then(|value| retry_after(value, SystemTime::now()));
            return Err(AttemptError {
                error: DownloadError::HttpError {
                    status,
                    url: self.url.to_string(),
                },
                retry_after,
            });
        }

        if let Some(pinned) = self.etag.and_then(crate::http::strong_etag)
            && let Some(actual) = resp.headers().get(ureq::http::header::ETAG)
            && actual.as_bytes() != pinned.as_bytes()
        {
            return Err(DownloadError::RangeUnsupported {
                url: self.url.to_string(),
            }
            .into());
        }

        // A range that does not start where it was asked to start, or that
        // describes a different resource than the one being downloaded,
        // means the server's idea of the file has diverged from ours; refuse
        // it entirely rather than splice bytes out of place.
        let content_range = resp
            .headers()
            .get(ureq::http::header::CONTENT_RANGE)
            .and_then(|h| h.to_str().ok())
            .and_then(|range| range.trim().strip_prefix("bytes "))
            .and_then(|range| range.split_once('/'));
        let Some((span, total)) = content_range else {
            return Err(DownloadError::RangeUnsupported {
                url: self.url.to_string(),
            }
            .into());
        };
        let matches = span.split_once('-').and_then(|(start, finish)| {
            Some((
                start.trim().parse::<u64>().ok()?,
                finish.trim().parse::<u64>().ok()?,
            ))
        }) == Some((*cursor, end))
            && total.trim().parse::<u64>() == Ok(self.total);
        if !matches {
            return Err(DownloadError::RangeUnsupported {
                url: self.url.to_string(),
            }
            .into());
        }

        let mut reader = resp.into_body().into_reader();
        let mut buffer = vec![0u8; CHUNK_BUFFER];
        loop {
            if *cursor > end {
                return Ok(());
            }
            // Never read past the chunk's last byte, whatever the server
            // sends; a body that overshoots its Content-Range must not leak
            // into the neighboring chunks.
            let want = (end + 1 - *cursor).min(buffer.len() as u64) as usize;
            let n = reader
                .read(&mut buffer[..want])
                .map_err(DownloadError::Io)?;
            if n == 0 {
                // The connection ended before this chunk's last byte.
                return Err(DownloadError::Io(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "chunk closed before its range was complete",
                ))
                .into());
            }
            if self.shared.cancel.load(Ordering::Relaxed) {
                return Err(DownloadError::Io(std::io::Error::new(
                    std::io::ErrorKind::Interrupted,
                    "cancelled",
                ))
                .into());
            }
            self.file.write_all_at(&buffer[..n], *cursor)?;
            *cursor += n as u64;
            self.shared.chunk_written[index].store(*cursor - start, Ordering::Release);
            let aggregate = self.shared.aggregate.fetch_add(n as u64, Ordering::Relaxed) + n as u64;
            self.maybe_report(aggregate);
        }
    }

    /// Checkpoints resume state and reports progress once per
    /// [`REPORT_INTERVAL`] aggregate bytes; one worker wins that right per
    /// interval, so the xattr and the bar advance in step.
    fn maybe_report(&self, aggregate: u64) {
        let mut reported = match self.shared.reported.try_lock() {
            Ok(reported) => reported,
            Err(std::sync::TryLockError::WouldBlock) => return,
            Err(std::sync::TryLockError::Poisoned(err)) => panic!("{err}"),
        };
        // A previous reporter may have recorded more recent progress.
        let aggregate = self.shared.aggregate.load(Ordering::Relaxed).max(aggregate);
        if aggregate.saturating_sub(*reported) < REPORT_INTERVAL {
            return;
        }
        *reported = aggregate;

        // The caller emits the final Chunk event after all workers finish.
        if aggregate < self.total
            && let Some(cb) = &self.progress
        {
            cb(Progress::Chunk {
                current: aggregate,
                total: self.total,
            });
        }

        let segments: Vec<SegmentProgress> = self
            .shared
            .ranges
            .iter()
            .enumerate()
            .map(|(index, &(start, end))| {
                SegmentProgress {
                    start,
                    end,
                    written: self.shared.chunk_written[index].load(Ordering::Acquire),
                }
            })
            .collect();
        let info = ResumeInfo {
            downloaded: segments.iter().map(|segment| segment.written).sum(),
            total: self.total,
            etag: self.etag.map(String::from),
            last_modified: None,
            segments: Some(segments),
        };
        // Snapshot the counters first, then flush their corresponding writes.
        // Writes concurrent with the flush can be refetched on resume.
        if let Err(err) = self.file.sync_data() {
            trace!(%err, "failed to sync data for resume checkpoint");
            return;
        }
        if let Err(err) = write_resume_file(self.file, &info) {
            trace!(path = %self.path.display(), %err, "failed to save resume checkpoint");
        }
    }
}

#[cfg(test)]
#[path = "segmented_tests.rs"]
mod tests;
