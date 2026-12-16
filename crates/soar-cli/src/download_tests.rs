use super::*;

#[test]
fn explicit_skip_overrides_automatic_confirmation() {
    let mut ctx = DownloadContext {
        regexes: vec![],
        globs: vec![],
        match_keywords: vec![],
        exclude_keywords: vec![],
        output: None,
        yes: false,
        progress_callback: Arc::new(|_| {}),
        exact_case: false,
        extract: false,
        extract_dir: None,
        skip_existing: false,
        force_overwrite: false,
        connections: 1,
    };
    assert_eq!(ctx.get_overwrite_mode(), OverwriteMode::Prompt);
    ctx.force_overwrite = true;
    assert_eq!(ctx.get_overwrite_mode(), OverwriteMode::Force);
    ctx.force_overwrite = false;
    ctx.yes = true;
    assert_eq!(ctx.get_overwrite_mode(), OverwriteMode::Force);
    ctx.skip_existing = true;
    assert_eq!(ctx.get_overwrite_mode(), OverwriteMode::Skip);
    ctx.yes = false;
    assert_eq!(ctx.get_overwrite_mode(), OverwriteMode::Skip);
}

fn package(repo: &str, version: &str) -> Package {
    Package {
        pkg_name: "ripgrep".into(),
        repo_name: repo.into(),
        version: version.into(),
        ..Default::default()
    }
}

fn versions(packages: &[Package]) -> Vec<(&str, &str)> {
    packages
        .iter()
        .map(|p| (p.repo_name.as_str(), p.version.as_str()))
        .collect()
}

#[test]
fn plain_name_downloads_the_newest_version() {
    let found = vec![package("soarpkgs", "15.2.0"), package("soarpkgs", "16.0.0")];
    let candidates = download_candidates(found, None);
    assert_eq!(versions(&candidates), [("soarpkgs", "16.0.0")]);
}

#[test]
fn named_version_downloads_that_version() {
    let found = vec![package("soarpkgs", "15.2.0"), package("soarpkgs", "16.0.0")];
    let candidates = download_candidates(found, Some("15.2.0"));
    assert_eq!(versions(&candidates), [("soarpkgs", "15.2.0")]);
}

#[test]
fn each_repository_offers_its_newest_version() {
    let found = vec![
        package("soarpkgs", "15.2.0"),
        package("other", "14.0.0"),
        package("soarpkgs", "16.0.0"),
        package("other", "14.1.0"),
    ];
    let candidates = download_candidates(found, None);
    assert_eq!(
        versions(&candidates),
        [("soarpkgs", "16.0.0"), ("other", "14.1.0")]
    );
}

#[test]
fn named_version_keeps_the_row_published_for_it() {
    let mut newer = package("soarpkgs", "16.0.0");
    newer.snapshots = Some(vec!["15.2.0".into()]);
    let found = vec![package("soarpkgs", "15.2.0"), newer];
    let candidates = download_candidates(found, Some("15.2.0"));
    assert_eq!(candidates[0].version, "15.2.0");
}
