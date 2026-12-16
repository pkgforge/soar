use super::PackageQuery;

#[test]
fn parses_every_supported_shape() {
    let q = PackageQuery::try_from("ripgrep").unwrap();
    assert_eq!(q.name.as_deref(), Some("ripgrep"));
    assert_eq!(q.family, None);

    let q = PackageQuery::try_from("bat/bat@0.24.0:bincache").unwrap();
    assert_eq!(q.family.as_deref(), Some("bat"));
    assert_eq!(q.name.as_deref(), Some("bat"));
    assert_eq!(q.version.as_deref(), Some("0.24.0"));
    assert_eq!(q.repo_name.as_deref(), Some("bincache"));
}

#[test]
fn a_third_segment_is_not_a_query() {
    // Unanchored, this matched from the middle and silently dropped `a`.
    assert!(PackageQuery::try_from("a/b/c").is_err());
}

struct WarnCounter(std::sync::Arc<std::sync::atomic::AtomicUsize>);

impl tracing::Subscriber for WarnCounter {
    fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        if *event.metadata().level() == tracing::Level::WARN {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    }

    fn enter(&self, _: &tracing::span::Id) {}

    fn exit(&self, _: &tracing::span::Id) {}
}

fn warnings_while_parsing(query: &str) -> usize {
    let count = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let dispatch = tracing::dispatcher::Dispatch::new(WarnCounter(count.clone()));
    tracing::dispatcher::with_default(&dispatch, || {
        PackageQuery::try_from(query).unwrap();
    });
    count.load(std::sync::atomic::Ordering::SeqCst)
}

#[test]
fn all_variants_query_does_not_warn() {
    assert_eq!(warnings_while_parsing("bat#all"), 0);
}

#[test]
fn pkg_id_query_warns_deprecation() {
    assert_eq!(warnings_while_parsing("cat#busybox"), 1);
}
