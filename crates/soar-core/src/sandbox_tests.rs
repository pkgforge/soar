use super::*;

#[test]
fn network_downgrade_fails_when_required() {
    let denied = NetworkConfig::default();
    assert!(!denied.allow_all);
    let result = build_ruleset_with_abi(ABI::V1, &[], &[], &denied, true);
    let message = result.unwrap_err().to_string();
    assert!(
        message.contains("full network"),
        "unexpected error: {message}"
    );
}

#[test]
fn network_downgrade_warns_but_passes_when_optional() {
    let denied = NetworkConfig::default();
    assert!(build_ruleset_with_abi(ABI::V1, &[], &[], &denied, false).is_ok());
}

#[test]
fn network_deny_enforced_on_capable_abi() {
    if !kernel_enforces(ABI::V4) {
        eprintln!("skipping: kernel lacks Landlock V4");
        return;
    }
    let denied = NetworkConfig::default();
    assert!(build_ruleset_with_abi(ABI::V4, &[], &[], &denied, true).is_ok());
    assert!(build_ruleset_with_abi(ABI::V4, &[], &[], &denied, false).is_ok());
}

fn kernel_enforces(abi: ABI) -> bool {
    use landlock::Compatible as _;
    landlock::Ruleset::default()
        .set_compatibility(landlock::CompatLevel::HardRequirement)
        .handle_access(landlock::AccessFs::from_all(abi))
        .and_then(|ruleset| ruleset.create())
        .is_ok()
}

#[test]
fn open_network_needs_no_restriction_on_any_abi() {
    let open = NetworkConfig::allow_all();
    assert!(build_ruleset_with_abi(ABI::V1, &[], &[], &open, true).is_ok());
}

#[test]
fn unsupported_landlock_fails_only_when_required() {
    assert!(check_landlock_support(true, true).is_ok());
    assert!(check_landlock_support(true, false).is_ok());
    assert!(check_landlock_support(false, false).is_ok());
    assert!(matches!(
        check_landlock_support(false, true),
        Err(SoarError::SandboxNotSupported)
    ));
}

#[test]
fn default_write_paths_keep_tmp() {
    let writes = default_write_paths();
    assert!(writes.iter().any(|p| p.as_os_str() == "/tmp"));
}

#[test]
fn default_read_paths_cover_nix() {
    let paths = default_read_paths();
    for expected in ["/nix/store", "/run/current-system/sw"] {
        assert!(
            paths.iter().any(|p| p.as_os_str() == expected),
            "{expected} missing from default read paths"
        );
    }
}

struct ProbeSubscriber;

impl tracing::Subscriber for ProbeSubscriber {
    fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}

    fn event(&self, _: &tracing::Event<'_>) {}

    fn enter(&self, _: &tracing::span::Id) {}

    fn exit(&self, _: &tracing::span::Id) {}
}

#[test]
fn sandboxed_run_succeeds_with_debug_subscriber_installed() {
    let dispatch = tracing::dispatcher::Dispatch::new(ProbeSubscriber);
    let _guard = tracing::dispatcher::set_default(&dispatch);
    let status = SandboxedCommand::new("echo sandbox-probe")
        .working_dir(std::env::temp_dir())
        .run()
        .expect("sandboxed run failed");
    assert!(status.success());
}

#[test]
fn required_sandbox_runs_where_fully_enforceable() {
    if !kernel_enforces(ABI::V5) {
        eprintln!("skipping: kernel cannot fully enforce the V5 ruleset");
        return;
    }
    let status = SandboxedCommand::new("echo required-probe")
        .working_dir(std::env::temp_dir())
        .config(SandboxConfig::new().require(true))
        .run()
        .expect("sandboxed run failed");
    assert!(status.success());
}

#[test]
fn sandboxed_run_keeps_tmp_writable() {
    let probe = std::env::temp_dir().join(format!("soar-sandbox-probe-{}", std::process::id()));
    let _ = std::fs::remove_file(&probe);
    let command = format!("touch {} && echo tmp-ok", probe.display());
    let status = SandboxedCommand::new(&command)
        .working_dir(std::env::temp_dir())
        .config(SandboxConfig::new())
        .run()
        .expect("sandboxed run failed");
    let wrote = probe.exists();
    let _ = std::fs::remove_file(&probe);
    assert!(status.success());
    assert!(wrote, "/tmp write inside the sandbox failed");
}

#[test]
fn deleted_working_dir_is_an_error() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().to_path_buf();
    let pid = unsafe { nix::libc::fork() };
    assert!(pid >= 0, "fork failed");
    if pid == 0 {
        let code = match run_without_cwd(&path) {
            Ok(()) => 0,
            Err(()) => 1,
        };
        unsafe { nix::libc::_exit(code) };
    }
    let mut status = 0;
    let waited = unsafe { nix::libc::waitpid(pid, &mut status, 0) };
    assert_eq!(waited, pid, "waitpid failed");
    assert!(
        nix::libc::WIFEXITED(status) && nix::libc::WEXITSTATUS(status) == 0,
        "child did not observe the expected error"
    );

    fn run_without_cwd(dir: &std::path::Path) -> Result<(), ()> {
        std::env::set_current_dir(dir).map_err(|_| ())?;
        std::fs::remove_dir_all(dir).map_err(|_| ())?;
        match SandboxedCommand::new("true")
            .config(SandboxConfig::disabled())
            .run()
        {
            Err(error) if error.to_string().contains("working directory") => Ok(()),
            _ => Err(()),
        }
    }
}
