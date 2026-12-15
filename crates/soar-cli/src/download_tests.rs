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
