use soar_events::{CollectorSink, SoarEvent};

use super::*;

#[test]
fn test_next_op_id_is_unique() {
    let id1 = next_op_id();
    let id2 = next_op_id();
    let id3 = next_op_id();
    assert_ne!(id1, id2);
    assert_ne!(id2, id3);
}

#[test]
fn test_progress_bridge_maps_all_variants() {
    let collector = Arc::new(CollectorSink::default());
    let events: EventSinkHandle = collector.clone();

    let bridge = create_progress_bridge(events, 1, "pkg".into());

    bridge(Progress::Preparing);
    bridge(Progress::Starting {
        total: 1000,
    });
    bridge(Progress::Resuming {
        current: 500,
        total: 1000,
    });
    bridge(Progress::Chunk {
        current: 750,
        total: 1000,
    });
    bridge(Progress::Complete {
        total: 1000,
    });
    bridge(Progress::Error);
    bridge(Progress::Aborted);
    bridge(Progress::Recovered);

    let events = collector.events();
    assert_eq!(events.len(), 8);

    match &events[0] {
        SoarEvent::DownloadPreparing {
            op_id,
            pkg_name,
        } => {
            assert_eq!(*op_id, 1);
            assert_eq!(pkg_name, "pkg");
        }
        other => panic!("expected DownloadPreparing, got {other:?}"),
    }
    assert!(matches!(
        &events[1],
        SoarEvent::DownloadStarting {
            total: 1000,
            ..
        }
    ));
    assert!(matches!(
        &events[2],
        SoarEvent::DownloadResuming {
            current: 500,
            total: 1000,
            ..
        }
    ));
    assert!(matches!(
        &events[3],
        SoarEvent::DownloadProgress {
            current: 750,
            total: 1000,
            ..
        }
    ));
    assert!(matches!(
        &events[4],
        SoarEvent::DownloadComplete {
            total: 1000,
            ..
        }
    ));
    assert!(matches!(&events[5], SoarEvent::DownloadRetry { .. }));
    assert!(matches!(&events[6], SoarEvent::DownloadAborted { .. }));
    assert!(matches!(&events[7], SoarEvent::DownloadRecovered { .. }));
}

fn chunk_positions(collector: &CollectorSink) -> Vec<u64> {
    collector
        .events()
        .iter()
        .filter_map(|event| {
            match event {
                SoarEvent::DownloadProgress {
                    current, ..
                } => Some(*current),
                _ => None,
            }
        })
        .collect()
}

#[test]
fn chunk_progress_is_throttled() {
    let collector = Arc::new(CollectorSink::default());
    let bridge = create_progress_bridge(collector.clone(), 1, "pkg".into());

    for current in 1..=1000 {
        bridge(Progress::Chunk {
            current,
            total: 1000,
        });
    }
    assert_eq!(
        chunk_positions(&collector),
        [1, 1000],
        "only the first chunk and the one that completes the download"
    );

    std::thread::sleep(PROGRESS_INTERVAL);
    bridge(Progress::Chunk {
        current: 1,
        total: 0,
    });
    bridge(Progress::Chunk {
        current: 2,
        total: 0,
    });
    assert_eq!(chunk_positions(&collector), [1, 1000, 1]);
}
