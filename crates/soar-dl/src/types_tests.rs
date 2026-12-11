use super::*;

#[test]
fn resume_info_segments_round_trip() {
    let info = ResumeInfo {
        downloaded: 100,
        total: 200,
        etag: None,
        last_modified: None,
        segments: Some(vec![SegmentProgress {
            start: 0,
            end: 99,
            written: 100,
        }]),
    };

    let json = serde_json::to_string(&info).unwrap();
    let deserialized: ResumeInfo = serde_json::from_str(&json).unwrap();
    assert_eq!(deserialized.segments.as_ref().unwrap()[0].written, 100);
}

#[test]
fn resume_info_without_segments_parses_from_old_json() {
    let old = r#"{"downloaded":10,"total":20,"etag":null,"last_modified":null}"#;
    let info: ResumeInfo = serde_json::from_str(old).unwrap();
    assert_eq!(info.downloaded, 10);
    assert!(info.segments.is_none());
}
