use std::{
    io::pipe,
    process::{Command, Stdio},
};

#[test]
fn closed_stdout_ends_soar_without_a_panic() {
    let home = tempfile::tempdir().unwrap();
    let (reader, writer) = pipe().unwrap();
    drop(reader);

    let output = Command::new(env!("CARGO_BIN_EXE_soar"))
        .args(["--no-progress", "env"])
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .env("HOME", home.path())
        .env("XDG_CONFIG_HOME", home.path().join(".config"))
        .env("XDG_DATA_HOME", home.path().join(".local/share"))
        .env("XDG_CACHE_HOME", home.path().join(".cache"))
        .env("XDG_STATE_HOME", home.path().join(".local/state"))
        .stdout(writer)
        .stderr(Stdio::piped())
        .output()
        .unwrap();

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!stderr.contains("panicked"), "{stderr}");
    assert!(output.status.success(), "{}: {stderr}", output.status);
}
