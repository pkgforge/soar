//! Checks a pin against what its URLs serve now: every artifact and extra
//! is downloaded and hashed, and every artifact is measured again, so an
//! install path that is not in the archive shows up before anyone installs.

use std::fs;

use crate::{
    Artifact, Extra,
    measure::{Measured, measure},
    repo::Pinned,
    resolve::fetch,
    write::{self, Fetched},
};

/// Downloads and measures everything that `pin` names, and returns every
/// way in which it differs from what the pin records.
///
/// # Errors
///
/// Returns a message when a scratch directory cannot be made.
pub fn verify(pin: &Pinned) -> Result<Vec<String>, String> {
    let scratch = tempfile::tempdir().map_err(|e| e.to_string())?;
    let mut problems = Vec::new();
    let package = &pin.package;
    for (i, (label, artifact)) in package.artifacts.iter().enumerate() {
        let what = format!("artifact `{label}`");
        let Some(url) = &artifact.url else {
            problems.push(format!("{what} has no `url`"));
            continue;
        };
        let work = scratch.path().join(format!("artifact-{i}"));
        fs::create_dir_all(&work).map_err(|e| e.to_string())?;
        let download = work.join("download");
        match fetch(url, &download) {
            Ok(fetched) => {
                let measured = measure(&download, artifact, &work.join("extracted"));
                problems.extend(compare_artifact(&what, artifact, &fetched, measured));
            }
            Err(e) => problems.push(format!("{what}: {e}")),
        }
        let _ = fs::remove_dir_all(&work);
    }
    let artifact_extras = package.artifacts.values().flat_map(|a| &a.extras);
    for (i, (to, extra)) in package.extras.iter().chain(artifact_extras).enumerate() {
        let what = format!("extra `{to}`");
        let Some(url) = &extra.url else {
            problems.push(format!("{what} is not resolved"));
            continue;
        };
        match fetch(url, &scratch.path().join(format!("extra-{i}"))) {
            Ok(fetched) => problems.extend(compare_extra(&what, extra, &fetched)),
            Err(e) => problems.push(format!("{what}: {e}")),
        }
    }
    Ok(problems)
}

/// Returns how the artifact `pinned`, called `what`, differs from the file
/// that was `fetched` and how it `measured`.
pub(crate) fn compare_artifact(
    what: &str,
    pinned: &Artifact,
    fetched: &Fetched,
    measured: Result<Measured, String>,
) -> Vec<String> {
    let mut problems = hashes(what, &pinned.blake3, &pinned.sha256, fetched);
    if pinned.size.is_some_and(|size| size != fetched.size) {
        problems.push(format!("{what}: the download is {} bytes", fetched.size));
    }
    match measured {
        Ok(measured) => {
            if pinned
                .format
                .is_some_and(|format| format != measured.format)
            {
                let format = write::format_name(measured.format);
                problems.push(format!("{what}: the download is {format}"));
            }
            if pinned.abi.as_ref().is_some_and(|abi| *abi != measured.abi) {
                let abi = write::abi(&measured.abi);
                problems.push(format!("{what}: the download needs {abi}"));
            }
        }
        Err(e) => problems.push(format!("{what}: {e}")),
    }
    problems
}

/// Returns how the extra `pinned`, called `what`, differs from the file
/// that was `fetched`.
pub(crate) fn compare_extra(what: &str, pinned: &Extra, fetched: &Fetched) -> Vec<String> {
    hashes(what, &pinned.blake3, &pinned.sha256, fetched)
}

fn hashes(
    what: &str,
    blake3: &Option<String>,
    sha256: &Option<String>,
    fetched: &Fetched,
) -> Vec<String> {
    let mut problems = Vec::new();
    if blake3.as_ref().is_some_and(|b| *b != fetched.blake3) {
        problems.push(format!(
            "{what}: the download has blake3 {}",
            fetched.blake3
        ));
    }
    if sha256.as_ref().is_some_and(|s| *s != fetched.sha256) {
        problems.push(format!(
            "{what}: the download has sha256 {}",
            fetched.sha256
        ));
    }
    problems
}

#[cfg(test)]
#[path = "verify_tests.rs"]
mod tests;
