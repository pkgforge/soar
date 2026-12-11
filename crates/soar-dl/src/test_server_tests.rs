use super::*;
use crate::http::Http;

#[test]
fn if_range_requires_a_matching_strong_etag() {
    let base = serve(vec![("/file".into(), b"abcdef".to_vec())]);
    let url = format!("{base}/file");
    assert_eq!(
        Http::fetch_range(&url, 0, 2, Some("\"test-etag\""), false)
            .unwrap()
            .status(),
        206
    );
    assert_eq!(
        Http::fetch_range(&url, 0, 2, Some("\"other\""), false)
            .unwrap()
            .status(),
        200
    );
}
