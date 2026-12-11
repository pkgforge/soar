use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use soar_dl::types::Progress;
use soar_events::{EventSinkHandle, OperationId, SoarEvent};

/// The shortest gap between two `DownloadProgress` events of one operation.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

/// Creates a soar-dl progress callback that bridges to SoarEvent emissions.
///
/// The returned closure can be passed to `PackageInstaller::new()` as the
/// `progress_callback` parameter.
///
/// soar-dl reports every read, so chunk progress is passed on at most once
/// per `PROGRESS_INTERVAL`, plus the chunk that completes the download.
pub fn create_progress_bridge(
    events: EventSinkHandle,
    op_id: OperationId,
    pkg_name: String,
) -> Arc<dyn Fn(Progress) + Send + Sync> {
    let last_chunk = Mutex::new(None::<Instant>);
    Arc::new(move |progress| {
        if let Progress::Chunk {
            current,
            total,
        } = progress
            && !(total > 0 && current >= total)
            && !due(&last_chunk)
        {
            return;
        }
        let event = match progress {
            Progress::Preparing => {
                SoarEvent::DownloadPreparing {
                    op_id,
                    pkg_name: pkg_name.clone(),
                }
            }
            Progress::Starting {
                total,
            } => {
                SoarEvent::DownloadStarting {
                    op_id,
                    pkg_name: pkg_name.clone(),
                    total,
                }
            }
            Progress::Resuming {
                current,
                total,
            } => {
                SoarEvent::DownloadResuming {
                    op_id,
                    pkg_name: pkg_name.clone(),
                    current,
                    total,
                }
            }
            Progress::Chunk {
                current,
                total,
            } => {
                SoarEvent::DownloadProgress {
                    op_id,
                    pkg_name: pkg_name.clone(),
                    current,
                    total,
                }
            }
            Progress::Complete {
                total,
            } => {
                SoarEvent::DownloadComplete {
                    op_id,
                    pkg_name: pkg_name.clone(),
                    total,
                }
            }
            Progress::Error => {
                SoarEvent::DownloadRetry {
                    op_id,
                    pkg_name: pkg_name.clone(),
                }
            }
            Progress::Aborted => {
                SoarEvent::DownloadAborted {
                    op_id,
                    pkg_name: pkg_name.clone(),
                }
            }
            Progress::Recovered => {
                SoarEvent::DownloadRecovered {
                    op_id,
                    pkg_name: pkg_name.clone(),
                }
            }
        };
        events.emit(event);
    })
}

/// Whether a chunk event is due, recording now as the last one if it is.
fn due(last: &Mutex<Option<Instant>>) -> bool {
    let mut last = last.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    if last.is_some_and(|at| now.duration_since(at) < PROGRESS_INTERVAL) {
        return false;
    }
    *last = Some(now);
    true
}

/// Generates a unique operation ID.
pub fn next_op_id() -> OperationId {
    static COUNTER: AtomicU64 = AtomicU64::new(1);
    COUNTER.fetch_add(1, Ordering::Relaxed)
}

#[cfg(test)]
#[path = "progress_tests.rs"]
mod tests;
