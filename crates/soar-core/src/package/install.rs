use std::{
    collections::HashMap,
    env, fs,
    io::{Read, Write},
    os::unix::fs::PermissionsExt,
    path::{Component, Path, PathBuf},
    process::Command,
    thread::sleep,
    time::Duration,
};

use jiff::Timestamp;
use serde_json::json;
use soar_config::{
    config::Config,
    packages::{BinaryMapping, BuildConfig, PackageHooks, SandboxConfig},
};
use soar_db::{
    models::types::PackageFile,
    repository::core::{CoreRepository, NewInstalledPackage},
};
use soar_dl::{
    download::Download,
    error::DownloadError,
    filter::Filter,
    oci::OciDownload,
    types::{OverwriteMode, Progress},
};
use soar_events::{BuildStage, EventSinkHandle, InstallStage, OperationId, SoarEvent};
use soar_utils::{hash::calculate_checksum, path::is_safe_component};
use tracing::{debug, trace, warn};

use crate::{
    SoarResult,
    constants::INSTALL_MARKER_FILE,
    database::{connection::DieselDatabase, models::Package},
    error::{ErrorContext, SoarError},
    package::{local::local_path_from_url, remove::remove_install_links, update_info::UpdateInfo},
    utils::get_extract_dir,
};

/// Fetch the side files an artifact does not carry itself.
///
/// One that published a hash is verified against it, on the same footing as
/// the artifact. A licence publishes none, because it is served from a branch
/// and is documentation rather than something that runs: pinning it would turn
/// an upstream copyright-year edit into a failed download.
async fn install_extras(
    package: &Package,
    install_dir: &Path,
    connections: usize,
) -> SoarResult<()> {
    let Some(extras) = &package.extra else {
        return Ok(());
    };
    for e in extras {
        if !is_safe_relative(&e.to) || through_link(install_dir, &e.to) {
            warn!(to = e.to, "skipping side file with unsafe name");
            continue;
        }
        let dest = install_dir.join(&e.to);
        if let Some(Err(err)) = dest.parent().map(fs::create_dir_all) {
            warn!(to = e.to, error = %err, "could not make a place for side file");
            continue;
        }
        // One left by an earlier attempt is held to the same rules as a fresh
        // download: kept only if it still matches its hash, or is not a
        // program when it has none.
        if dest.is_dir() {
            warn!(
                to = e.to,
                "side file would replace a directory; not installed"
            );
            continue;
        }
        if dest.exists() {
            let trusted = match &e.blake3 {
                Some(sum) => calculate_checksum(&dest).is_ok_and(|a| a.eq_ignore_ascii_case(sum)),
                None => !is_elf(&dest),
            };
            if trusted {
                continue;
            }
            fs::remove_file(&dest)
                .with_context(|| format!("removing unverified side file {}", dest.display()))?;
            if e.blake3.is_none() {
                warn!(
                    file = e.to,
                    "side file is a program with no published hash; not installed"
                );
                continue;
            }
        }
        let mut dl = Download::new(&e.url)
            .output(dest.to_string_lossy())
            .overwrite(OverwriteMode::Skip)
            .connections(connections);
        if let Some(sum) = e.blake3.as_ref() {
            dl = dl.checksum(sum);
        }
        match dl.execute() {
            Ok(_) => {
                // A side file is usually a licence, but it can be a binary an
                // upstream ships separately, and that has to be runnable to be
                // worth linking. Only one checked against a published hash is
                // trusted to run; an unchecked one is not kept at all, since
                // linking would make it runnable again.
                if is_elf(&dest) {
                    if e.blake3.is_none() {
                        fs::remove_file(&dest).with_context(|| {
                            format!("removing unverified side file {}", dest.display())
                        })?;
                        warn!(
                            file = e.to,
                            "side file is a program with no published hash; not installed"
                        );
                        continue;
                    }
                    fs::set_permissions(&dest, std::fs::Permissions::from_mode(0o755)).ok();
                }
                debug!(file = %dest.display(), "installed side file")
            }
            Err(err) => {
                // A missing licence should not abandon a working install, but
                // it must not pass unnoticed either.
                fs::remove_file(&dest).ok();
                warn!(url = e.url, error = %err, "could not install side file");
            }
        }
    }
    Ok(())
}

/// Clears `to` so an extracted entry can be renamed over it.
///
/// A leftover symlink is removed as a link, never followed. Missing
/// paths are left for the rename.
fn clear_for_promotion(to: &Path) {
    match fs::symlink_metadata(to) {
        Ok(meta) if meta.is_dir() => {
            fs::remove_dir_all(to).ok();
        }
        Ok(_) => {
            fs::remove_file(to).ok();
        }
        Err(_) => {}
    }
}

/// Lay the package out as its recipe describes: each listed file at its own
/// path, aliases beside it, and nothing else kept.
///
/// Built in a staging directory and swapped in at the end. Resolving a source
/// can fail, and pruning first would leave a package with its binary deleted
/// and nothing to put back.
pub fn apply_file_layout(
    files: &[PackageFile],
    install_dir: &Path,
    artifact: &Path,
) -> SoarResult<()> {
    let staging = install_dir.join(".soar-layout");
    // A shipped symlink at the staging path is dropped as a link, never
    // followed.
    match fs::symlink_metadata(&staging) {
        Ok(meta) if meta.file_type().is_symlink() => {
            fs::remove_file(&staging).ok();
        }
        Ok(meta) if meta.is_dir() => {
            fs::remove_dir_all(&staging).ok();
        }
        _ => {}
    }
    fs::create_dir_all(&staging)
        .with_context(|| format!("creating staging directory {}", staging.display()))?;

    // An archive may ship its directories read-only, and moving a file out of
    // one needs write permission on the directory itself.
    crate::package::remove::make_tree_writable(install_dir);

    // Every step taken, so a failure part-way can undo them in reverse.
    let mut journal = Vec::new();
    let placed = match place_files(files, install_dir, artifact, &staging, &mut journal) {
        Ok(placed) => placed,
        Err(err) => {
            // Leave the package as it was found rather than half emptied: the
            // caller may retry, and the sources are only in the staging
            // directory this call is about to remove.
            for step in journal.into_iter().rev() {
                match step {
                    Step::Moved {
                        from,
                        to,
                    } => fs::rename(&to, &from).ok(),
                    Step::Created(path) if path.is_dir() && !path.is_symlink() => {
                        fs::remove_dir(&path).ok()
                    }
                    Step::Created(path) => fs::remove_file(&path).ok(),
                };
            }
            fs::remove_dir_all(&staging).ok();
            return Err(err);
        }
    };

    // Nothing resolved means the recipe and the artifact disagree, which most
    // often means the download never extracted. Keeping what is there would
    // record a package with no commands in it and still report success, so the
    // install fails here instead.
    if placed == 0 {
        fs::remove_dir_all(&staging).ok();
        return Err(SoarError::Custom(format!(
            "none of the {} files listed by {} were found in the artifact",
            files.len(),
            install_dir.display()
        )));
    }

    for entry in fs::read_dir(install_dir)
        .with_context(|| format!("reading {}", install_dir.display()))?
        .flatten()
    {
        let path = entry.path();
        // The install marker is soar's own bookkeeping, not package content:
        // removing it here loses the record an interrupted install resumes from.
        if path == staging || entry.file_name() == INSTALL_MARKER_FILE {
            continue;
        }
        if path.is_dir() && !path.is_symlink() {
            fs::remove_dir_all(&path).ok();
        } else {
            fs::remove_file(&path).ok();
        }
    }
    for entry in fs::read_dir(&staging)
        .with_context(|| format!("reading {}", staging.display()))?
        .flatten()
    {
        let to = install_dir.join(entry.file_name());
        fs::rename(entry.path(), &to)
            .with_context(|| format!("moving {} into place", to.display()))?;
    }
    fs::remove_dir_all(&staging).ok();
    Ok(())
}

/// A step of laying out a package, which a failed layout undoes.
enum Step {
    /// A file or directory moved from `from` to `to`.
    Moved { from: PathBuf, to: PathBuf },
    /// A path that did not exist before: a directory, a copy or a link.
    Created(PathBuf),
}

/// Creates the directories missing on the way to `path`, recording each.
fn create_parents(path: &Path, journal: &mut Vec<Step>) -> SoarResult<()> {
    let Some(parent) = path.parent() else {
        return Ok(());
    };
    let missing: Vec<PathBuf> = parent
        .ancestors()
        .take_while(|dir| fs::symlink_metadata(dir).is_err())
        .map(Path::to_path_buf)
        .collect();
    for dir in missing.into_iter().rev() {
        fs::create_dir(&dir).with_context(|| format!("creating {}", dir.display()))?;
        journal.push(Step::Created(dir));
    }
    Ok(())
}

/// Move each listed file into the staging directory, recording every step
/// in `journal`. Returns how many were placed.
fn place_files(
    files: &[PackageFile],
    install_dir: &Path,
    artifact: &Path,
    staging: &Path,
    journal: &mut Vec<Step>,
) -> SoarResult<usize> {
    let present = walk_dir_files(install_dir, staging);
    let mut sources = Vec::new();
    for file in files {
        if !is_safe_relative(&file.to) {
            warn!(to = file.to, "skipping file with an unsafe target");
            continue;
        }
        let Some(source) = resolve_source(&file.source, install_dir, &present, artifact) else {
            warn!(
                source = file.source,
                to = file.to,
                "file not found in the artifact"
            );
            continue;
        };
        sources.push((file, source));
    }
    // Moving a directory takes everything below it, so a source inside
    // another one would be gone, or missing from it, depending on the order.
    for (i, (file, source)) in sources.iter().enumerate() {
        let overlapping = sources[..i].iter().find(|(_, other)| {
            if other == source {
                source.is_dir()
            } else {
                source.starts_with(other) || other.starts_with(source)
            }
        });
        if let Some((other, _)) = overlapping {
            return Err(SoarError::Custom(format!(
                "`{}` and `{}` take overlapping paths from the artifact",
                other.source, file.source
            )));
        }
    }

    // Where a source ended up, for the second entry that names the same file.
    let mut taken: HashMap<PathBuf, PathBuf> = HashMap::new();
    let mut placed = 0usize;
    for (file, source) in sources {
        // A directory placed earlier can bring links of its own, and writing
        // through one would land outside the package.
        if through_link(staging, &file.to) {
            return Err(SoarError::Custom(format!(
                "`{}` would be written through a link in the package",
                file.to
            )));
        }
        let dest = staging.join(&file.to);
        // A directory placed earlier can already hold this path, and
        // replacing it would lose what was there with no way to put it back.
        if fs::symlink_metadata(&dest).is_ok() {
            return Err(SoarError::Custom(format!(
                "`{}` is already placed by an earlier entry",
                file.to
            )));
        }
        create_parents(&dest, journal)?;
        // A file listed twice under different names was consumed by the first
        // move, so the second is a copy of where it landed.
        match taken.get(&source) {
            Some(already) => {
                // Recorded first, so that a copy cut short is removed too.
                journal.push(Step::Created(dest.clone()));
                fs::copy(already, &dest).with_context(|| format!("copying to {}", file.to))?;
            }
            None => {
                fs::rename(&source, &dest).with_context(|| format!("placing {}", file.to))?;
                journal.push(Step::Moved {
                    from: source.clone(),
                    to: dest.clone(),
                });
                taken.insert(source, dest.clone());
            }
        }
        placed += 1;

        for alias in &file.alias {
            if !is_safe_relative(alias) || through_link(staging, alias) {
                warn!(alias, "skipping alias with an unsafe target");
                continue;
            }
            let link = staging.join(alias);
            if create_parents(&link, journal).is_err() {
                warn!(alias, "could not make a place for alias");
                continue;
            }
            // relative, so the package directory stays movable
            if let Some(target) = relative_to(alias, &file.to)
                && std::os::unix::fs::symlink(&target, &link).is_ok()
            {
                journal.push(Step::Created(link));
            }
        }

        if !file.env.is_empty() {
            write_env_wrapper(file, install_dir, staging)?;
        }
    }
    Ok(placed)
}

fn write_env_wrapper(file: &PackageFile, install_dir: &Path, staging: &Path) -> SoarResult<()> {
    let Some(name) = file
        .to
        .strip_prefix("bin/")
        .filter(|name| is_safe_component(name))
    else {
        warn!(
            to = file.to,
            "env only applies to bin/ files with a safe name"
        );
        return Ok(());
    };
    let mut names = vec![name];
    for alias in &file.alias {
        match alias.strip_prefix("bin/").filter(|a| is_safe_component(a)) {
            Some(alias) => names.push(alias),
            None => warn!(alias, "skipping env wrapper for alias outside bin/"),
        }
    }
    let install_dir = install_dir.display().to_string();
    // The install path is data, so nothing in it may expand inside the quotes.
    let literal_dir = install_dir
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('$', "\\$")
        .replace('`', "\\`");
    let mut exports = String::new();
    let valid_key = |k: &str| {
        !k.is_empty()
            && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
            && !k.starts_with(|c: char| c.is_ascii_digit())
    };
    for entry in &file.env {
        let Some((key, value)) = entry.split_once('=').filter(|(k, _)| valid_key(k)) else {
            return Err(SoarError::Custom(format!(
                "invalid env entry {entry:?}; expected KEY=VALUE with a shell variable name"
            )));
        };
        // Double quotes keep $VAR and $(...) live for expansion at run time.
        let escaped = value
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
            .replace("{install_dir}", &literal_dir);
        exports.push_str(&format!("export {key}=\"{escaped}\"\n"));
    }
    let wrapper_dir = staging.join(".wrappers");
    fs::create_dir_all(&wrapper_dir)
        .with_context(|| format!("creating {}", wrapper_dir.display()))?;
    // One wrapper per name, each exec'ing its own bin path, so a multi-call
    // binary still sees the invoked name in argv[0].
    for name in names {
        let target = format!("{install_dir}/bin/{name}").replace('\'', "'\\''");
        let script = format!("#!/bin/sh\n{exports}exec '{target}' \"$@\"\n");
        let wrapper = wrapper_dir.join(name);
        fs::write(&wrapper, script).with_context(|| format!("writing {}", wrapper.display()))?;
        fs::set_permissions(&wrapper, fs::Permissions::from_mode(0o755))
            .with_context(|| format!("making {} executable", wrapper.display()))?;
    }
    Ok(())
}

/// The path `target` has when read from the directory holding `link`.
///
/// Nearly every alias is a sibling of what it points at, which is just the
/// file's own name, but nothing in the format requires that.
fn relative_to(link: &str, target: &str) -> Option<PathBuf> {
    let link_dir: Vec<&str> = link.split('/').collect();
    let link_dir = &link_dir[..link_dir.len().saturating_sub(1)];
    let target_parts: Vec<&str> = target.split('/').collect();
    let shared = link_dir
        .iter()
        .zip(&target_parts)
        .take_while(|(a, b)| a == b)
        .count();
    let mut out = PathBuf::new();
    for _ in shared..link_dir.len() {
        out.push("..");
    }
    for part in &target_parts[shared..] {
        out.push(part);
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

/// Whether a path stays inside the directory it is joined to, and out of
/// `.wrappers`, which belongs to the env wrappers soar writes there.
fn is_safe_relative(path: &str) -> bool {
    let mut components = Path::new(path).components();
    !path.is_empty()
        && !Path::new(path).is_absolute()
        && components.clone().next() != Some(Component::Normal(".wrappers".as_ref()))
        && components.all(|c| matches!(c, Component::Normal(_)))
}

/// Whether `path`, or a directory on the way to it, is a symbolic link
/// under `base`. A component that does not exist ends the walk.
fn through_link(base: &Path, path: &str) -> bool {
    let mut at = base.to_path_buf();
    for component in Path::new(path).components() {
        at.push(component);
        match fs::symlink_metadata(&at) {
            Ok(meta) if meta.file_type().is_symlink() => return true,
            Ok(_) => {}
            Err(_) => return false,
        }
    }
    false
}

/// Every regular file under `dir`, skipping the staging directory.
fn walk_dir_files(dir: &Path, skip: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path == skip || path.is_symlink() {
            continue;
        }
        if path.is_dir() {
            out.extend(walk_dir_files(&path, skip));
        } else {
            out.push(path);
        }
    }
    out
}

/// Find a listed source among the extracted files.
///
/// An empty source means the artifact is itself the file, which is the case for
/// a bare binary. Otherwise the recorded path is tried as written, then without
/// its leading component, since an archive with a single top-level directory
/// has it promoted away. A source that names a directory takes the directory
/// with everything below it. The file name alone is the last resort.
fn resolve_source(
    source: &str,
    install_dir: &Path,
    present: &[PathBuf],
    artifact: &Path,
) -> Option<PathBuf> {
    // An empty source means the download itself, which is how a bare binary or
    // an AppImage says "the artifact is the file".
    if source.is_empty() {
        return artifact.exists().then(|| artifact.to_path_buf());
    }
    let rel_of = |p: &PathBuf| {
        p.strip_prefix(install_dir)
            .unwrap_or(p)
            .to_string_lossy()
            .to_string()
    };
    // As written first, then without the leading component, since an archive
    // with a single top-level directory has it promoted away.
    let mut patterns = vec![source.to_string()];
    if let Some((_, rest)) = source.split_once('/') {
        patterns.push(rest.to_string());
    }
    // Each spelling is tried as a file and as a directory before the next,
    // so the path as written wins over a stripped one that happens to exist.
    for pattern in &patterns {
        if let Some(hit) = present.iter().find(|p| rel_of(p) == *pattern) {
            return Some(hit.clone());
        }
        let dir = install_dir.join(pattern);
        if is_safe_relative(pattern) && !through_link(install_dir, pattern) && dir.is_dir() {
            return Some(dir);
        }
    }
    // Last resort, the file name alone: an archive that was extracted but not
    // promoted still has everything under the extraction directory.
    let name = source.rsplit('/').next().unwrap_or(source);
    let mut hits = present
        .iter()
        .filter(|p| p.file_name().is_some_and(|n| n == name));
    let first = hits.next()?.clone();
    // Same-name files make the pick a guess; keep it working, but loudly.
    if let Some(second) = hits.next() {
        warn!(
            source = source,
            first = %first.display(),
            second = %second.display(),
            "multiple files share the source name; using the first"
        );
    }
    Some(first)
}

/// Give every ELF under `dir` the executable bit.
///
/// Archive members carry whatever permissions the upstream tarball recorded,
/// and some ship binaries as 0644. The downloaded file is chmodded on the way
/// in, but files that only appear after extraction were being left
/// unexecutable.
fn mark_elfs_executable(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_symlink() {
            continue;
        }
        if path.is_dir() {
            mark_elfs_executable(&path);
        } else if is_elf(&path) {
            fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).ok();
        }
    }
}

/// Returns `true` if the file at `path` starts with the ELF magic bytes.
///
/// AppImages and plain binaries are ELF and need the executable bit; archives
/// are not and are extracted instead.
fn is_elf(path: &Path) -> bool {
    let mut magic = [0u8; 4];
    fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut magic))
        .is_ok()
        && magic == *b"\x7fELF"
}

/// Early validation of relative paths before download.
/// Rejects absolute paths and paths with a `..` component.
fn validate_relative_path(relative_path: &str, path_type: &str) -> SoarResult<()> {
    let path = Path::new(relative_path);
    if path.is_absolute() {
        return Err(SoarError::Custom(format!(
            "{} '{}' must be a relative path, not absolute",
            path_type, relative_path
        )));
    }

    if path.components().any(|c| c == Component::ParentDir) {
        return Err(SoarError::Custom(format!(
            "{} '{}' contains path traversal components",
            path_type, relative_path
        )));
    }

    Ok(())
}

/// Validate that a path is contained within a base directory (post-extraction check).
/// Returns the canonicalized path if valid, or an error if the path escapes the base.
fn validate_path_containment(
    base_dir: &Path,
    relative_path: &str,
    path_type: &str,
) -> SoarResult<PathBuf> {
    let joined_path = base_dir.join(relative_path);

    let canonical_base = base_dir
        .canonicalize()
        .with_context(|| format!("canonicalizing base directory {}", base_dir.display()))?;

    let canonical_path = joined_path.canonicalize().with_context(|| {
        format!(
            "canonicalizing {} path {}",
            path_type,
            joined_path.display()
        )
    })?;

    if !canonical_path.starts_with(&canonical_base) {
        return Err(SoarError::Custom(format!(
            "{} '{}' escapes install directory (path traversal)",
            path_type, relative_path
        )));
    }

    Ok(canonical_path)
}

use crate::utils::substitute_placeholders;

/// Marker content to verify partial install matches current package
#[derive(Debug, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct InstallMarker {
    #[serde(default)]
    pub pkg_id: Option<String>,
    pub version: String,
    pub bsum: Option<String>,
}

impl InstallMarker {
    pub fn read_from_dir(install_dir: &Path) -> Option<Self> {
        let marker_path = install_dir.join(INSTALL_MARKER_FILE);
        let content = fs::read_to_string(&marker_path).ok()?;
        serde_json::from_str(&content).ok()
    }

    pub fn matches_package(&self, package: &Package) -> bool {
        self.pkg_id == package.pkg_id
            && self.version == package.version
            && self.bsum == package.bsum
    }
}

pub struct PackageInstaller {
    package: Package,
    install_dir: PathBuf,
    progress_callback: Option<std::sync::Arc<dyn Fn(Progress) + Send + Sync>>,
    db: DieselDatabase,
    config: Config,
    globs: Vec<String>,
    nested_extract: Option<String>,
    extract_root: Option<String>,
    hooks: Option<PackageHooks>,
    build: Option<BuildConfig>,
    sandbox: Option<SandboxConfig>,
    arch_map: Option<std::collections::HashMap<String, String>>,
    zsync: Option<ZsyncSeed>,
    integrate: bool,
    events: EventSinkHandle,
    op_id: OperationId,
}

/// A zsync feed and the installed copy to rebuild the new artifact from.
///
/// An AppImage release changes a fraction of a file measured in tens of
/// megabytes, so the blocks the old copy already holds are worth reusing.
#[derive(Clone, Debug)]
pub struct ZsyncSeed {
    /// URL of the zsync control file describing the new artifact.
    pub url: String,
    /// The installed artifact to take unchanged blocks from.
    pub seed: PathBuf,
}

#[derive(Clone, Default, Debug)]
pub struct InstallTarget {
    pub package: Package,
    pub existing_install: Option<crate::database::models::InstalledPackage>,
    pub pinned: bool,
    /// Install beside the package's other versions instead of replacing
    /// them, as asking for a version by name does.
    pub keep_others: bool,
    pub profile: Option<String>,
    pub portable: Option<String>,
    pub portable_home: Option<String>,
    pub portable_config: Option<String>,
    pub portable_share: Option<String>,
    pub portable_cache: Option<String>,
    pub entrypoint: Option<String>,
    pub binaries: Option<Vec<BinaryMapping>>,
    pub nested_extract: Option<String>,
    pub extract_root: Option<String>,
    pub hooks: Option<PackageHooks>,
    pub build: Option<BuildConfig>,
    pub sandbox: Option<SandboxConfig>,
    pub arch_map: Option<std::collections::HashMap<String, String>>,
    /// Set when the new artifact can be rebuilt from the installed one.
    pub zsync: Option<ZsyncSeed>,
    /// Link a local file where it lies instead of copying it in.
    pub integrate: bool,
}

impl PackageInstaller {
    #[allow(clippy::too_many_arguments)]
    pub async fn new<P: AsRef<Path>>(
        target: &InstallTarget,
        install_dir: P,
        progress_callback: Option<std::sync::Arc<dyn Fn(Progress) + Send + Sync>>,
        db: DieselDatabase,
        globs: Vec<String>,
        config: Config,
        events: EventSinkHandle,
        op_id: OperationId,
    ) -> SoarResult<Self> {
        let install_dir = install_dir.as_ref().to_path_buf();
        let package = &target.package;
        trace!(
            pkg_name = package.pkg_name,
            pkg_id = package.pkg_id,
            install_dir = %install_dir.display(),
            "creating package installer"
        );
        let profile = config.default_profile.clone();

        // Early validation of extract_root and nested_extract paths
        if let Some(ref extract_root) = target.extract_root {
            validate_relative_path(extract_root, "extract_root")?;
        }
        if let Some(ref nested_extract) = target.nested_extract {
            validate_relative_path(nested_extract, "nested_extract")?;
        }

        // Check if there's a pending install for this exact version we can resume
        let has_pending = db.with_conn(|conn| {
            CoreRepository::has_pending_install(
                conn,
                package.pkg_id.as_deref(),
                &package.pkg_name,
                &package.repo_name,
                &package.version,
            )
        })?;

        trace!(
            pkg_id = package.pkg_id,
            pkg_name = package.pkg_name,
            repo_name = package.repo_name,
            version = package.version,
            has_pending = has_pending,
            "checking for pending install"
        );

        let needs_new_record = if has_pending {
            trace!("resuming existing pending install");
            false
        } else {
            match &target.existing_install {
                None => true,
                Some(existing) => existing.version != package.version || existing.is_installed,
            }
        };

        if needs_new_record {
            trace!(
                "inserting new package record for version {}",
                package.version
            );
            let repo_name = &package.repo_name;
            let pkg_id = package.pkg_id.as_deref();
            let pkg_name = &package.pkg_name;
            let pkg_type = package.pkg_type.as_deref();
            let version = &package.version;
            let size = package.ghcr_size.unwrap_or(package.size.unwrap_or(0)) as i64;
            let installed_path = install_dir.to_string_lossy();
            let installed_date = Timestamp::now().strftime("%Y-%m-%d %H:%M:%S").to_string();

            // Clean up any orphaned pending installs (different versions) before creating new record
            let orphaned_paths = db.with_conn(|conn| {
                CoreRepository::delete_pending_installs(conn, pkg_id, pkg_name, repo_name)
            })?;
            for path in orphaned_paths {
                let path = std::path::Path::new(&path);
                if path.exists() {
                    fs::remove_dir_all(path).ok();
                }
            }

            let new_package = NewInstalledPackage {
                repo_name,
                pkg_id,
                pkg_name,
                pkg_family: package.pkg_family.as_deref(),
                pkg_type,
                version,
                size,
                checksum: None,
                installed_path: &installed_path,
                installed_date: &installed_date,
                profile: &profile,
                pinned: target.pinned,
                is_installed: false,
                detached: false,
                unlinked: false,
                provides: None,
                install_patterns: Some(json!(globs)),
                download_url: None,
                update_info: None,
                file_stamps: None,
            };

            db.with_conn(|conn| CoreRepository::insert(conn, &new_package))?;
        }

        Ok(Self {
            package: package.clone(),
            install_dir,
            progress_callback,
            db,
            config,
            globs,
            nested_extract: target.nested_extract.clone(),
            extract_root: target.extract_root.clone(),
            hooks: target.hooks.clone(),
            build: target.build.clone(),
            sandbox: target.sandbox.clone(),
            arch_map: target.arch_map.clone(),
            zsync: target.zsync.clone(),
            integrate: target.integrate,
            events,
            op_id,
        })
    }

    /// Run a hook command with environment variables set.
    fn run_hook(&self, hook_name: &str, command: &str) -> SoarResult<()> {
        use super::hooks::{HookEnv, run_hook};

        let env = HookEnv {
            pkg_id: self.package.pkg_id.as_deref().unwrap_or_default(),
            install_dir: &self.install_dir,
            pkg_name: &self.package.pkg_name,
            pkg_version: &self.package.version,
        };

        self.events.emit(SoarEvent::Installing {
            op_id: self.op_id,
            pkg_name: self.package.pkg_name.clone(),
            stage: InstallStage::RunningHook(hook_name.to_string()),
        });

        run_hook(hook_name, command, &env, self.sandbox.as_ref())
    }

    /// Run post_download hook if configured.
    pub fn run_post_download_hook(&self) -> SoarResult<()> {
        if let Some(ref hooks) = self.hooks
            && let Some(ref cmd) = hooks.post_download
        {
            self.run_hook("post_download", cmd)?;
        }
        Ok(())
    }

    /// Run post_extract hook if configured.
    pub fn run_post_extract_hook(&self) -> SoarResult<()> {
        if let Some(ref hooks) = self.hooks
            && let Some(ref cmd) = hooks.post_extract
        {
            self.run_hook("post_extract", cmd)?;
        }
        Ok(())
    }

    /// Run post_install hook if configured.
    pub fn run_post_install_hook(&self) -> SoarResult<()> {
        if let Some(ref hooks) = self.hooks
            && let Some(ref cmd) = hooks.post_install
        {
            self.run_hook("post_install", cmd)?;
        }
        Ok(())
    }

    /// Check if build dependencies are available.
    fn check_build_dependencies(&self, deps: &[String]) -> SoarResult<()> {
        for dep in deps {
            let result = Command::new("which").arg(dep).output();

            match result {
                Ok(output) if !output.status.success() => {
                    warn!("Build dependency '{}' not found in PATH", dep);
                }
                Err(_) => {
                    warn!("Could not check for build dependency '{}'", dep);
                }
                _ => {
                    trace!("Build dependency '{}' found", dep);
                }
            }
        }
        Ok(())
    }

    /// Run build commands if configured.
    pub fn run_build(&self) -> SoarResult<()> {
        use crate::sandbox;

        let build_config = match &self.build {
            Some(config) if !config.commands.is_empty() => config,
            _ => return Ok(()),
        };

        debug!(
            "building package {} with {} commands",
            self.package.pkg_name,
            build_config.commands.len()
        );

        if !build_config.dependencies.is_empty() {
            self.check_build_dependencies(&build_config.dependencies)?;
        }

        let bin_dir = self.config.get_bin_path()?;
        let nproc = std::thread::available_parallelism()
            .map(|p| p.get().to_string())
            .unwrap_or_else(|_| "1".to_string());

        let sandbox_enabled = self.sandbox.as_ref().is_none_or(|s| s.is_enabled());
        let use_sandbox = sandbox_enabled && sandbox::is_landlock_supported();

        if use_sandbox {
            debug!("running build with Landlock sandbox");
        } else if !sandbox_enabled {
            debug!(
                "sandbox explicitly disabled, running build without sandbox ({} commands)",
                build_config.commands.len()
            );
        } else {
            if self.sandbox.as_ref().is_some_and(|s| s.is_required()) {
                return Err(SoarError::Custom(
                    "Build requires sandbox but Landlock is not available on this system. \
                     Either upgrade to Linux 5.13+ or set sandbox.require = false."
                        .into(),
                ));
            }
            warn!(
                "Landlock not supported, running build without sandbox ({} commands)",
                build_config.commands.len()
            );
        }

        let total_commands = build_config.commands.len();

        if use_sandbox {
            self.events.emit(SoarEvent::Building {
                op_id: self.op_id,
                pkg_name: self.package.pkg_name.clone(),
                stage: BuildStage::Sandboxing,
            });
        }

        for (i, cmd) in build_config.commands.iter().enumerate() {
            debug!(
                "running build command {}/{}: {}",
                i + 1,
                total_commands,
                cmd
            );

            self.events.emit(SoarEvent::Building {
                op_id: self.op_id,
                pkg_name: self.package.pkg_name.clone(),
                stage: BuildStage::Running {
                    command_index: i,
                    total_commands,
                },
            });

            let status = if use_sandbox {
                let env_vars: Vec<(&str, String)> = vec![
                    (
                        "INSTALL_DIR",
                        self.install_dir.to_string_lossy().to_string(),
                    ),
                    ("BIN_DIR", bin_dir.to_string_lossy().to_string()),
                    ("PKG_NAME", self.package.pkg_name.clone()),
                    ("PKG_ID", self.package.pkg_id.clone().unwrap_or_default()),
                    ("PKG_VERSION", self.package.version.clone()),
                    ("NPROC", nproc.clone()),
                ];

                let mut sandbox_cmd = sandbox::SandboxedCommand::new(cmd)
                    .working_dir(&self.install_dir)
                    .read_path(&bin_dir)
                    .envs(env_vars);

                if let Some(s) = &self.sandbox {
                    let config = sandbox::SandboxConfig::new()
                        .with_network(if s.allows_network() {
                            sandbox::NetworkConfig::allow_all()
                        } else {
                            sandbox::NetworkConfig::default()
                        })
                        .require(s.is_required());
                    sandbox_cmd = sandbox_cmd.config(config);
                    for path in &s.fs_read {
                        sandbox_cmd = sandbox_cmd.read_path(path);
                    }
                    for path in &s.fs_write {
                        sandbox_cmd = sandbox_cmd.write_path(path);
                    }
                }
                sandbox_cmd.run()?
            } else {
                Command::new("sh")
                    .arg("-c")
                    .arg(cmd)
                    .env("INSTALL_DIR", &self.install_dir)
                    .env("BIN_DIR", &bin_dir)
                    .env("PKG_NAME", &self.package.pkg_name)
                    .env("PKG_ID", self.package.pkg_id.as_deref().unwrap_or_default())
                    .env("PKG_VERSION", &self.package.version)
                    .env("NPROC", &nproc)
                    .current_dir(&self.install_dir)
                    .status()
                    .with_context(|| format!("executing build command {}", i + 1))?
            };

            if !status.success() {
                return Err(SoarError::Custom(format!(
                    "Build command {} failed with exit code: {}",
                    i + 1,
                    status.code().unwrap_or(-1)
                )));
            }

            self.events.emit(SoarEvent::Building {
                op_id: self.op_id,
                pkg_name: self.package.pkg_name.clone(),
                stage: BuildStage::CommandComplete {
                    command_index: i,
                },
            });
        }

        debug!("build completed successfully");
        Ok(())
    }

    fn write_marker(&self) -> SoarResult<()> {
        fs::create_dir_all(&self.install_dir).with_context(|| {
            format!("creating install directory {}", self.install_dir.display())
        })?;

        let marker = InstallMarker {
            pkg_id: self.package.pkg_id.clone(),
            version: self.package.version.clone(),
            bsum: self.package.bsum.clone(),
        };

        let marker_path = self.install_dir.join(INSTALL_MARKER_FILE);
        let mut file = fs::File::create(&marker_path)
            .with_context(|| format!("creating marker file {}", marker_path.display()))?;
        let content = serde_json::to_string(&marker)
            .map_err(|e| SoarError::Custom(format!("Failed to serialize marker: {e}")))?;
        file.write_all(content.as_bytes())
            .with_context(|| format!("writing marker file {}", marker_path.display()))?;

        Ok(())
    }

    fn remove_marker(&self) -> SoarResult<()> {
        let marker_path = self.install_dir.join(INSTALL_MARKER_FILE);
        if marker_path.exists() {
            fs::remove_file(&marker_path)
                .with_context(|| format!("removing marker file {}", marker_path.display()))?;
        }
        Ok(())
    }

    /// Check an artifact against the checksum its package pins, where it pins
    /// one, and discard it on a mismatch.
    ///
    /// The direct-download path hands this to the downloader. The paths that
    /// assemble the file themselves have to ask for it, and OCI and zsync
    /// transfers especially so: what they verify against comes from the
    /// artifact's own host, whereas a pinned checksum comes from the
    /// repository.
    fn verify_pinned_checksum(&self, path: &Path, source: &str) -> SoarResult<()> {
        let Some(ref bsum) = self.package.bsum else {
            return Ok(());
        };
        let actual = calculate_checksum(path)?;
        if &actual != bsum {
            fs::remove_file(path).ok();
            return Err(SoarError::Custom(format!(
                "Checksum mismatch for {source}: expected {bsum}, got {actual}"
            )));
        }
        Ok(())
    }

    /// Install a package from a local file by copying it into the install
    /// directory (and extracting it when it is an archive), mirroring the
    /// relevant post-download steps of [`Download::execute`].
    fn copy_local_source(
        &self,
        src: &Path,
        dest: &Path,
        extract: bool,
        extract_dir: &Path,
    ) -> SoarResult<PathBuf> {
        if !src.is_file() {
            return Err(SoarError::Custom(format!(
                "Local source is not a file: {}",
                src.display()
            )));
        }

        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("creating directory {}", parent.display()))?;
        }

        fs::copy(src, dest)
            .with_context(|| format!("copying {} to {}", src.display(), dest.display()))?;

        self.verify_pinned_checksum(dest, &src.display().to_string())?;

        // ELF binaries (including AppImages) need the executable bit; archives
        // are extracted below instead of being run directly.
        if is_elf(dest) {
            fs::set_permissions(dest, std::fs::Permissions::from_mode(0o755))
                .with_context(|| format!("setting permissions on {}", dest.display()))?;
        }

        // Extraction is offered for every install, so what the file actually is
        // decides: a local AppImage or bare binary is not an archive and is
        // left alone rather than failing.
        if extract && compak::detect_from_file(dest).is_ok() {
            debug!(archive = %dest.display(), dest = %extract_dir.display(), "extracting local archive");
            compak::extract_archive(dest, extract_dir).map_err(|e| {
                SoarError::Custom(format!(
                    "Failed to extract archive {}: {}",
                    dest.display(),
                    e
                ))
            })?;
        }

        Ok(dest.to_path_buf())
    }

    /// Integrate a local file by linking to it where it lies, so the package
    /// is only ever as current as that file.
    fn link_local_source(&self, src: &Path, dest: &Path) -> SoarResult<PathBuf> {
        if !src.is_file() {
            return Err(SoarError::Custom(format!(
                "Local source is not a file: {}",
                src.display()
            )));
        }

        if compak::detect_from_file(src).is_ok() {
            return Err(SoarError::Custom(format!(
                "Cannot integrate {}: an archive has to be extracted, so install it instead",
                src.display()
            )));
        }

        self.verify_pinned_checksum(src, &src.display().to_string())?;

        if is_elf(src) {
            let mode = fs::metadata(src)
                .with_context(|| format!("reading metadata of {}", src.display()))?
                .permissions()
                .mode();
            // The source is the user's own file: never chmod it. A
            // non-runnable file links fine and fails at exec time.
            if mode & 0o111 != 0o111 {
                warn!(
                    source = %src.display(),
                    "integrated file is not executable; make it executable yourself, soar leaves your files alone"
                );
            }
        }

        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("creating directory {}", parent.display()))?;
        }

        // A link left by an interrupted attempt would make the new one fail.
        if dest.symlink_metadata().is_ok() {
            fs::remove_file(dest).with_context(|| format!("removing {}", dest.display()))?;
        }

        std::os::unix::fs::symlink(src, dest)
            .with_context(|| format!("linking {} to {}", dest.display(), src.display()))?;

        Ok(dest.to_path_buf())
    }

    pub async fn download_package(&self) -> SoarResult<Option<String>> {
        debug!(
            pkg_name = self.package.pkg_name,
            pkg_id = self.package.pkg_id,
            "starting package download"
        );
        self.write_marker()?;

        let package = &self.package;
        let output_path = self.install_dir.join(&package.pkg_name);

        // fallback to download_url for repositories without ghcr
        let (url, output_path) = if let Some(ref ghcr_pkg) = self.package.ghcr_pkg {
            debug!("source: {} (OCI)", ghcr_pkg);
            (ghcr_pkg, &self.install_dir)
        } else {
            debug!("source: {}", self.package.download_url);
            (&self.package.download_url, &output_path.to_path_buf())
        };

        if self.package.ghcr_pkg.is_some() {
            trace!(url = url.as_str(), "using OCI/GHCR download");
            let mut dl = OciDownload::new(url.as_str())
                .output(output_path.to_string_lossy())
                .parallel(self.config.ghcr_concurrency.unwrap_or(8))
                .connections(self.config.download_concurrency.unwrap_or(8))
                .overwrite(OverwriteMode::Skip);

            if let Some(ref cb) = self.progress_callback {
                let cb = cb.clone();
                dl = dl.progress(move |p| {
                    cb(p);
                });
            }

            if !self.globs.is_empty() {
                dl = dl.filter(Filter {
                    globs: self.globs.clone(),
                    ..Default::default()
                });
            }

            let mut retries = 0;
            let mut last_error: Option<DownloadError> = None;
            loop {
                if retries > 5 {
                    if let Some(ref callback) = self.progress_callback {
                        callback(Progress::Aborted);
                    }
                    // Return error after max retries
                    return Err(last_error
                        .unwrap_or_else(|| {
                            DownloadError::Multiple {
                                errors: vec!["Download failed after 5 retries".into()],
                                transient: false,
                            }
                        })
                        .into());
                }
                match dl.clone().execute() {
                    Ok(_) => {
                        debug!("OCI download completed successfully");
                        break;
                    }
                    Err(err) => {
                        if err.is_transient() {
                            warn!(
                                retry = retries,
                                "download failed, retrying after delay: {err}"
                            );
                            sleep(Duration::from_secs(5));
                            retries += 1;
                            if retries > 1
                                && let Some(ref callback) = self.progress_callback
                            {
                                callback(Progress::Error);
                            }
                            last_error = Some(err);
                        } else {
                            return Err(err.into());
                        }
                    }
                }
            }

            // A layer is checked against its digest, but the digest comes from
            // the registry. The binary is held to the repository's checksum
            // before any hook or build step runs against it.
            let binary = self.install_dir.join(&self.package.pkg_name);
            if binary.is_file() {
                self.verify_pinned_checksum(&binary, url)?;
            }

            // Run post_download hook for OCI packages
            // For OCI packages, content is directly placed, so post_extract also applies
            self.run_post_download_hook()?;
            self.run_post_extract_hook()?;
            self.run_build()?;

            Ok(None)
        } else {
            let extract_dir = get_extract_dir(&self.install_dir);

            // Offer extraction unconditionally: the downloader detects the
            // format by magic number and leaves non-archives alone. Relying
            // on pkg_type meant an archive published as "static" installed
            // as an unusable compressed file.
            let should_extract = true;

            let file_path = if let Some(seed) = self.zsync.clone() {
                trace!(
                    url = seed.url,
                    "rebuilding from the installed copy over zsync"
                );
                let callback = self.progress_callback.clone();
                soar_dl::zsync::download(
                    &seed.url,
                    &seed.seed,
                    output_path,
                    callback.map(|cb| move |p| cb(p)),
                )?;
                self.verify_pinned_checksum(output_path, &seed.url)?;
                output_path.to_path_buf()
            } else if let Some(local_src) = local_path_from_url(url) {
                // Only soar builds packages under the reserved `local` name.
                // A repository naming a file on this machine would otherwise
                // have it copied into place.
                if self.package.repo_name != "local" {
                    return Err(SoarError::Custom(format!(
                        "Refusing to install {} from {}: a repository package cannot use a local file URL",
                        self.package.pkg_name, self.package.repo_name
                    )));
                }
                if self.integrate {
                    trace!(source = %local_src.display(), "integrating local file in place");
                    self.link_local_source(local_src, output_path)?
                } else {
                    trace!(source = %local_src.display(), "installing from local file");
                    self.copy_local_source(local_src, output_path, should_extract, &extract_dir)?
                }
            } else {
                trace!(url = url.as_str(), "using direct download");
                let mut dl = Download::new(url.as_str())
                    .output(output_path.to_string_lossy())
                    .overwrite(OverwriteMode::Skip)
                    .extract(should_extract)
                    .extract_to(&extract_dir)
                    .connections(self.config.download_concurrency.unwrap_or(8));

                if let Some(ref bsum) = self.package.bsum {
                    dl = dl.checksum(bsum);
                }

                if let Some(ref cb) = self.progress_callback {
                    let cb = cb.clone();
                    dl = dl.progress(move |p| {
                        cb(p);
                    });
                }

                dl.execute()?
            };

            self.run_post_download_hook()?;

            let checksum = if PathBuf::from(&file_path).exists() {
                Some(calculate_checksum(&file_path)?)
            } else {
                None
            };

            let extract_path = PathBuf::from(&extract_dir);
            let extracted = extract_path.exists();
            if extracted {
                fs::remove_file(file_path).ok();

                for entry in fs::read_dir(&extract_path)
                    .with_context(|| format!("reading {} directory", extract_path.display()))?
                {
                    let entry = entry.with_context(|| {
                        format!("reading entry from directory {}", extract_path.display())
                    })?;
                    let from = entry.path();
                    let to = self.install_dir.join(entry.file_name());
                    // Renaming a directory rewrites its `..`, so the directory
                    // itself needs the write bit; archives shipping 0555 dirs
                    // would otherwise fail to promote. Lstat: a shipped link
                    // moves as a link, never chmodded through.
                    if let Ok(meta) = fs::symlink_metadata(&from) {
                        let mode = meta.permissions().mode();
                        if meta.is_dir() && mode & 0o200 == 0 {
                            fs::set_permissions(
                                &from,
                                std::fs::Permissions::from_mode(mode | 0o200),
                            )
                            .ok();
                        }
                    }
                    // A leftover link is dropped as a link, never followed.
                    clear_for_promotion(&to);
                    fs::rename(&from, &to).with_context(|| {
                        format!("renaming {} to {}", from.display(), to.display())
                    })?;
                }

                fs::remove_dir_all(&extract_path).ok();
            }

            // Archives conventionally wrap everything in one versioned
            // directory (foo-1.2.3-x86_64/). Nothing downstream can guess that
            // name, so when extraction leaves exactly one directory behind and
            // no extract_root was given, treat it as the root.
            let auto_root = if self.extract_root.is_none() && extracted {
                let mut dirs = Vec::new();
                let mut files = 0usize;
                if let Ok(rd) = fs::read_dir(&self.install_dir) {
                    for entry in rd.flatten() {
                        let name = entry.file_name();
                        if name.to_string_lossy().starts_with('.') {
                            continue;
                        }
                        if entry.path().is_dir() {
                            dirs.push(name.to_string_lossy().to_string());
                        } else {
                            files += 1;
                        }
                    }
                }
                if files == 0 && dirs.len() == 1 {
                    debug!(root = %dirs[0], "auto-detected single extract root");
                    Some(dirs.remove(0))
                } else {
                    None
                }
            } else {
                None
            };

            // Handle extract_root: move contents from subdirectory to install root
            if let Some(ref root_dir) = self.extract_root.clone().or(auto_root) {
                let root_dir = substitute_placeholders(
                    root_dir,
                    Some(&self.package.version),
                    self.arch_map.as_ref(),
                );
                let root_path =
                    validate_path_containment(&self.install_dir, &root_dir, "extract_root")?;

                if root_path.is_dir() {
                    debug!(
                        "applying extract_root: moving contents from {} to {}",
                        root_path.display(),
                        self.install_dir.display()
                    );

                    // A file inside the root can share the root's own name
                    // (age/age). Promoting it would target the directory
                    // currently being drained, and the clobber below would
                    // delete the rest of the package. Move the root aside
                    // first so source and destination can never collide.
                    let staged = self.install_dir.join(".soar_extract_root");
                    fs::remove_dir_all(&staged).ok();
                    fs::rename(&root_path, &staged).with_context(|| {
                        format!("staging {} for promotion", root_path.display())
                    })?;
                    let root_path = staged;

                    // Move all contents from root_path to install_dir
                    for entry in fs::read_dir(&root_path).with_context(|| {
                        format!("reading extract_root directory {}", root_path.display())
                    })? {
                        let entry = entry.with_context(|| {
                            format!("reading entry from directory {}", root_path.display())
                        })?;
                        let from = entry.path();
                        let to = self.install_dir.join(entry.file_name());
                        clear_for_promotion(&to);
                        fs::rename(&from, &to).with_context(|| {
                            format!("moving {} to {}", from.display(), to.display())
                        })?;
                    }
                    fs::remove_dir_all(&root_path).ok();
                } else {
                    warn!("extract_root '{}' not found in package", root_dir);
                }
            }

            if let Some(files) = self.package.files.as_deref().filter(|f| !f.is_empty()) {
                apply_file_layout(files, &self.install_dir, output_path)?;
            }

            if extracted {
                mark_elfs_executable(&self.install_dir);
            }

            install_extras(
                &self.package,
                &self.install_dir,
                self.config.download_concurrency.unwrap_or(8),
            )
            .await?;

            // Handle nested_extract: extract an archive within the package
            if let Some(ref nested_archive) = self.nested_extract {
                let nested_archive = substitute_placeholders(
                    nested_archive,
                    Some(&self.package.version),
                    self.arch_map.as_ref(),
                );
                let archive_path = validate_path_containment(
                    &self.install_dir,
                    &nested_archive,
                    "nested_extract",
                )?;

                if archive_path.is_file() {
                    debug!("extracting nested archive: {}", archive_path.display());
                    let nested_extract_dir = get_extract_dir(&self.install_dir);

                    compak::extract_archive(&archive_path, &nested_extract_dir).map_err(|e| {
                        SoarError::Custom(format!(
                            "Failed to extract nested archive {}: {}",
                            archive_path.display(),
                            e
                        ))
                    })?;

                    fs::remove_file(&archive_path).ok();

                    // Move extracted contents to install_dir
                    let nested_extract_path = PathBuf::from(&nested_extract_dir);
                    if nested_extract_path.exists() {
                        for entry in fs::read_dir(&nested_extract_path).with_context(|| {
                            format!(
                                "reading nested extract directory {}",
                                nested_extract_path.display()
                            )
                        })? {
                            let entry = entry.with_context(|| {
                                format!(
                                    "reading entry from directory {}",
                                    nested_extract_path.display()
                                )
                            })?;
                            let from = entry.path();
                            let to = self.install_dir.join(entry.file_name());
                            clear_for_promotion(&to);
                            fs::rename(&from, &to).with_context(|| {
                                format!("moving {} to {}", from.display(), to.display())
                            })?;
                        }
                        fs::remove_dir_all(&nested_extract_path).ok();
                    }
                } else {
                    warn!(
                        "nested_extract archive '{}' not found in package",
                        nested_archive
                    );
                }
            }

            self.run_post_extract_hook()?;
            self.run_build()?;

            Ok(checksum)
        }
    }

    /// Marks the install as finished and returns the id of its row.
    pub async fn record(
        &self,
        unlinked: bool,
        portable: Option<&str>,
        portable_home: Option<&str>,
        portable_config: Option<&str>,
        portable_share: Option<&str>,
        portable_cache: Option<&str>,
    ) -> SoarResult<i32> {
        debug!(
            pkg_name = self.package.pkg_name,
            pkg_id = self.package.pkg_id,
            unlinked = unlinked,
            "recording installation"
        );
        let package = &self.package;
        let repo_name = &package.repo_name;
        let pkg_name = &package.pkg_name;
        let pkg_id = package.pkg_id.as_deref();
        let version = &package.version;
        let size = package.ghcr_size.unwrap_or(package.size.unwrap_or(0)) as i64;
        let checksum = package.bsum.as_deref();
        let provides = package.provides.clone();

        let installed_date = Timestamp::now().strftime("%Y-%m-%d %H:%M:%S").to_string();

        let installed_path = self.install_dir.to_string_lossy();
        let record_id: Option<i32> = self.db.with_conn(|conn| {
            CoreRepository::record_installation(
                conn,
                repo_name,
                pkg_name,
                pkg_id,
                version,
                size,
                provides,
                checksum,
                &installed_date,
                &installed_path,
            )
        })?;

        let record_id = record_id.ok_or_else(|| {
            SoarError::Custom(format!(
                "Failed to record installation for {}: package not found in database",
                pkg_name
            ))
        })?;

        // Only a local or URL install needs its source recorded; a repository
        // package is found again through the index. The update feed lives in
        // the artifact, which is in place by the time this runs.
        if repo_name == "local" {
            // An integrated file is the user's to replace, so it is given no
            // feed that would have soar install a copy over it.
            let update_info = if self.integrate {
                None
            } else {
                UpdateInfo::raw_from_artifact(self.install_dir.join(pkg_name))
            };
            self.db.with_conn(|conn| {
                CoreRepository::set_install_source(
                    conn,
                    record_id,
                    Some(package.download_url.as_str()),
                    update_info.as_deref(),
                )
            })?;
        }

        if portable.is_some()
            || portable_home.is_some()
            || portable_config.is_some()
            || portable_share.is_some()
            || portable_cache.is_some()
        {
            let base_dir = env::current_dir()
                .map_err(|_| SoarError::Custom("Error retrieving current directory".into()))?;

            let resolve_path = |opt: Option<&str>| -> Option<String> {
                opt.map(|p| {
                    if p.is_empty() {
                        String::new()
                    } else {
                        let path = PathBuf::from(p);
                        let absolute = if path.is_absolute() {
                            path
                        } else {
                            base_dir.join(path)
                        };
                        absolute.to_string_lossy().into_owned()
                    }
                })
            };

            let portable_path = resolve_path(portable);
            let portable_home = resolve_path(portable_home);
            let portable_config = resolve_path(portable_config);
            let portable_share = resolve_path(portable_share);
            let portable_cache = resolve_path(portable_cache);

            self.db.with_conn(|conn| {
                CoreRepository::upsert_portable(
                    conn,
                    record_id,
                    portable_path.as_deref(),
                    portable_home.as_deref(),
                    portable_config.as_deref(),
                    portable_share.as_deref(),
                    portable_cache.as_deref(),
                )
            })?;
        }

        if !unlinked {
            let others = self.db.with_conn(|conn| {
                CoreRepository::unlink_others(
                    conn,
                    pkg_name,
                    &self.package.repo_name,
                    pkg_id,
                    self.package.pkg_family.as_deref(),
                    version,
                )
            })?;

            // This install's links are already in place, so only what still
            // points into another install is left to remove.
            for path in others {
                let path = PathBuf::from(path);
                if path != self.install_dir {
                    remove_install_links(&self.config, &path, None)?;
                }
            }
        }

        self.remove_marker()?;

        Ok(record_id)
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        path::{Path, PathBuf},
    };

    use soar_db::models::types::{PackageExtra, PackageFile};
    use tempfile::tempdir;

    use super::{
        Package, apply_file_layout, calculate_checksum, clear_for_promotion, install_extras,
        relative_to, resolve_source, validate_relative_path,
    };

    /// Runs `install_extras`, which never waits on anything, to completion.
    fn install_side_files(package: &Package, dir: &Path) {
        let future = std::pin::pin!(install_extras(package, dir, 8));
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        match std::future::Future::poll(future, &mut cx) {
            std::task::Poll::Ready(result) => result.unwrap(),
            std::task::Poll::Pending => panic!("install_extras waited"),
        }
    }

    /// A package with one side file at `to`, served from nowhere, so any
    /// download attempt fails.
    fn with_side_file(to: &str, blake3: Option<String>) -> Package {
        Package {
            extra: Some(vec![PackageExtra {
                url: "http://127.0.0.1:9/unreachable".into(),
                to: to.into(),
                blake3,
                sha256: None,
            }]),
            ..Default::default()
        }
    }

    #[test]
    fn a_leftover_program_without_a_hash_is_removed() {
        let dir = tempdir().unwrap();
        let program = dir.path().join("helper");
        fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
        fs::write(dir.path().join("LICENSE"), "text").unwrap();

        install_side_files(&with_side_file("helper", None), dir.path());
        install_side_files(&with_side_file("LICENSE", None), dir.path());

        assert!(!program.exists());
        assert!(dir.path().join("LICENSE").exists());
    }

    #[test]
    fn a_leftover_side_file_is_kept_only_while_it_matches_its_hash() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("helper");
        fs::copy(std::env::current_exe().unwrap(), &file).unwrap();
        let sum = calculate_checksum(&file).unwrap();

        install_side_files(
            &with_side_file("helper", Some(sum.to_uppercase())),
            dir.path(),
        );
        assert!(file.exists(), "a matching file was dropped");

        install_side_files(&with_side_file("helper", Some("0".repeat(64))), dir.path());
        assert!(!file.exists(), "a mismatched file was kept");
    }

    #[test]
    fn a_side_file_can_go_in_a_directory() {
        let dir = tempdir().unwrap();
        let sum = calculate_checksum(std::env::current_exe().unwrap()).unwrap();
        fs::create_dir_all(dir.path().join("bin")).unwrap();
        fs::copy(
            std::env::current_exe().unwrap(),
            dir.path().join("bin/helper"),
        )
        .unwrap();

        install_side_files(&with_side_file("bin/helper", Some(sum)), dir.path());

        assert!(dir.path().join("bin/helper").is_file());
    }

    #[test]
    fn a_side_file_is_never_written_through_a_link() {
        use std::os::unix::fs::symlink;
        let root = tempdir().unwrap();
        let outside = root.path().join("outside");
        let install = root.path().join("install");
        fs::create_dir_all(&outside).unwrap();
        fs::create_dir_all(&install).unwrap();
        fs::write(outside.join("LICENSE"), "keep").unwrap();
        symlink(&outside, install.join("share")).unwrap();

        install_side_files(
            &with_side_file("share/LICENSE", Some("0".repeat(64))),
            &install,
        );

        assert_eq!(fs::read(outside.join("LICENSE")).unwrap(), b"keep");
    }

    #[test]
    fn alias_beside_its_target_is_just_the_name() {
        assert_eq!(
            relative_to("bin/fdfind", "bin/fd").unwrap(),
            Path::new("fd")
        );
    }

    #[test]
    fn extract_paths_reject_only_parent_components() {
        for ok in ["foo..bar", "a/..b", "..a/b", "./bin", "a/b"] {
            assert!(validate_relative_path(ok, "extract_root").is_ok(), "{ok}");
        }
        for bad in ["..", "../x", "a/../b", "a/..", "/abs"] {
            assert!(
                validate_relative_path(bad, "extract_root").is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn alias_in_another_directory_climbs_out() {
        assert_eq!(
            relative_to("share/man/man1/fdfind.1", "share/man/man1/fd.1").unwrap(),
            Path::new("fd.1")
        );
        assert_eq!(
            relative_to("bin/fd", "libexec/fd").unwrap(),
            Path::new("../libexec/fd")
        );
        assert_eq!(relative_to("fd", "bin/fd").unwrap(), Path::new("bin/fd"));
    }

    #[test]
    fn ambiguous_basename_resolves_to_first_match() {
        let present = vec![PathBuf::from("/pkg/a/tool"), PathBuf::from("/pkg/b/tool")];
        let hit = resolve_source(
            "bin/tool",
            Path::new("/pkg"),
            &present,
            Path::new("/artifact"),
        );
        assert_eq!(hit, Some(PathBuf::from("/pkg/a/tool")));
    }

    #[test]
    fn promotion_clears_a_planted_link_without_following_it() {
        use std::os::unix::fs::symlink;
        let root = tempdir().unwrap();
        let outside = root.path().join("outside");
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("keep"), b"keep").unwrap();

        let link = root.path().join("to");
        symlink(&outside, &link).unwrap();
        clear_for_promotion(&link);

        assert!(link.symlink_metadata().is_err(), "link itself is gone");
        assert_eq!(fs::read(outside.join("keep")).unwrap(), b"keep");
    }

    #[test]
    fn promotion_still_clears_real_directories_files_and_nothing() {
        let root = tempdir().unwrap();
        let dir = root.path().join("dir");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("f"), b"x").unwrap();
        clear_for_promotion(&dir);
        assert!(!dir.exists());

        let file = root.path().join("file");
        fs::write(&file, b"x").unwrap();
        clear_for_promotion(&file);
        assert!(!file.exists());

        clear_for_promotion(&root.path().join("missing"));
    }

    #[test]
    fn layout_drops_a_planted_staging_link_without_following_it() {
        use std::os::unix::fs::symlink;
        let root = tempdir().unwrap();
        let install = root.path().join("install");
        fs::create_dir_all(&install).unwrap();
        fs::write(install.join("tool"), b"tool").unwrap();

        let outside = root.path().join("outside");
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("keep"), b"keep").unwrap();
        symlink(&outside, install.join(".soar-layout")).unwrap();

        let files = vec![PackageFile {
            source: "tool".to_string(),
            to: "bin/tool".to_string(),
            alias: Vec::new(),
            env: Vec::new(),
        }];
        apply_file_layout(&files, &install, &install.join("tool")).unwrap();

        assert!(install.join("bin").join("tool").exists());
        assert_eq!(fs::read(outside.join("keep")).unwrap(), b"keep");
        assert!(!install.join(".soar-layout").exists());
    }

    #[test]
    fn env_files_get_a_wrapper_in_the_layout() {
        use std::os::unix::fs::PermissionsExt;
        let root = tempdir().unwrap();
        let install = root.path().join("install");
        fs::create_dir_all(&install).unwrap();
        fs::write(install.join("tool"), b"tool").unwrap();

        let files = vec![PackageFile {
            source: "tool".to_string(),
            to: "bin/tool".to_string(),
            alias: vec!["bin/tool-alias".to_string()],
            env: vec![
                "TOOL_HOME={install_dir}/share".to_string(),
                "plain=it's fine".to_string(),
                "CFG=$HOME/.config/tool".to_string(),
            ],
        }];
        apply_file_layout(&files, &install, &install.join("tool")).unwrap();

        let wrapper = install.join(".wrappers").join("tool");
        assert!(install.join("bin").join("tool").exists());
        let script = fs::read_to_string(&wrapper).unwrap();
        assert!(script.starts_with("#!/bin/sh\n"));
        assert!(script.contains(&format!("export TOOL_HOME=\"{}/share\"", install.display())));
        assert!(script.contains("export plain=\"it's fine\""));
        assert!(script.contains("export CFG=\"$HOME/.config/tool\""));
        assert!(script.contains(&format!("exec '{}/bin/tool' \"$@\"", install.display())));
        let mode = wrapper.metadata().unwrap().permissions().mode();
        assert_eq!(mode & 0o111, 0o111);

        let alias_wrapper = install.join(".wrappers").join("tool-alias");
        let alias_script = fs::read_to_string(&alias_wrapper).unwrap();
        assert!(alias_script.contains("export TOOL_HOME="));
        assert!(alias_script.contains(&format!(
            "exec '{}/bin/tool-alias' \"$@\"",
            install.display()
        )));
    }

    #[test]
    fn env_outside_bin_writes_no_wrapper() {
        let root = tempdir().unwrap();
        let install = root.path().join("install");
        fs::create_dir_all(&install).unwrap();
        fs::write(install.join("share"), b"share").unwrap();

        let files = vec![PackageFile {
            source: "share".to_string(),
            to: "share/tool".to_string(),
            alias: Vec::new(),
            env: vec!["A=1".to_string()],
        }];
        apply_file_layout(&files, &install, &install.join("share")).unwrap();

        assert!(install.join("share").join("tool").exists());
        assert!(!install.join(".wrappers").exists());
    }

    #[test]
    fn files_cannot_occupy_the_wrapper_dir() {
        let root = tempdir().unwrap();
        let install = root.path().join("install");
        fs::create_dir_all(&install).unwrap();
        fs::write(install.join("tool"), b"tool").unwrap();
        fs::write(install.join("data"), b"data").unwrap();
        fs::write(install.join("extra"), b"extra").unwrap();

        let files = vec![
            PackageFile {
                source: "data".to_string(),
                to: "share/data".to_string(),
                alias: vec![".wrappers/tool".to_string()],
                env: Vec::new(),
            },
            PackageFile {
                source: "extra".to_string(),
                to: ".wrappers/extra".to_string(),
                alias: Vec::new(),
                env: Vec::new(),
            },
            PackageFile {
                source: "tool".to_string(),
                to: "bin/tool".to_string(),
                alias: Vec::new(),
                env: vec!["A=1".to_string()],
            },
        ];
        apply_file_layout(&files, &install, &install.join("tool")).unwrap();

        let wrappers = install.join(".wrappers");
        assert_eq!(fs::read(install.join("share/data")).unwrap(), b"data");
        let wrapper = wrappers.join("tool");
        assert!(fs::symlink_metadata(&wrapper).unwrap().is_file());
        assert!(
            fs::read_to_string(&wrapper)
                .unwrap()
                .contains("export A=\"1\"")
        );
        assert!(!wrappers.join("extra").exists());
    }

    #[test]
    fn install_dir_stays_literal_in_env_values() {
        let root = tempdir().unwrap();
        let install = root.path().join("in$stall`x`");
        fs::create_dir_all(&install).unwrap();
        fs::write(install.join("tool"), b"tool").unwrap();

        let files = vec![PackageFile {
            source: "tool".to_string(),
            to: "bin/tool".to_string(),
            alias: Vec::new(),
            env: vec!["H={install_dir}/$HOME".to_string()],
        }];
        apply_file_layout(&files, &install, &install.join("tool")).unwrap();

        let script = fs::read_to_string(install.join(".wrappers").join("tool")).unwrap();
        let dir = root.path().display();
        assert!(script.contains(&format!("export H=\"{dir}/in\\$stall\\`x\\`/$HOME\"")));
    }

    #[test]
    fn invalid_env_entry_fails_the_install() {
        let root = tempdir().unwrap();
        let install = root.path().join("install");
        fs::create_dir_all(&install).unwrap();
        fs::write(install.join("tool"), b"tool").unwrap();

        let files = vec![PackageFile {
            source: "tool".to_string(),
            to: "bin/tool".to_string(),
            alias: Vec::new(),
            env: vec!["no-equals-sign".to_string()],
        }];
        assert!(apply_file_layout(&files, &install, &install.join("tool")).is_err());
        assert!(install.join("tool").exists());
        assert!(!install.join(".soar-layout").exists());
    }

    #[test]
    fn layout_takes_a_whole_directory() {
        let root = tempdir().unwrap();
        let install = root.path().join("install");
        fs::create_dir_all(install.join("pkg-1.0/share/man/man1")).unwrap();
        fs::write(install.join("pkg-1.0/tool"), b"tool").unwrap();
        fs::write(install.join("pkg-1.0/share/man/man1/tool.1"), b"man").unwrap();
        fs::write(install.join("pkg-1.0/share/junk"), b"junk").unwrap();

        let files = vec![
            PackageFile {
                source: "pkg-1.0/tool".to_string(),
                to: "bin/tool".to_string(),
                alias: Vec::new(),
                env: Vec::new(),
            },
            PackageFile {
                source: "pkg-1.0/share/man".to_string(),
                to: "share/man".to_string(),
                alias: Vec::new(),
                env: Vec::new(),
            },
        ];
        apply_file_layout(&files, &install, &install.join("tool")).unwrap();

        assert_eq!(
            fs::read(install.join("share/man/man1/tool.1")).unwrap(),
            b"man"
        );
        assert!(install.join("bin/tool").is_file());
        assert!(!install.join("share/junk").exists());
        assert!(!install.join("pkg-1.0").exists());
    }

    fn file(source: &str, to: &str) -> PackageFile {
        PackageFile {
            source: source.to_string(),
            to: to.to_string(),
            alias: Vec::new(),
            env: Vec::new(),
        }
    }

    #[test]
    fn layout_refuses_a_directory_behind_a_link() {
        use std::os::unix::fs::symlink;
        let root = tempdir().unwrap();
        let install = root.path().join("install");
        let outside = root.path().join("outside");
        fs::create_dir_all(outside.join("sub")).unwrap();
        fs::write(outside.join("sub/keep"), b"keep").unwrap();
        fs::create_dir_all(&install).unwrap();
        fs::write(install.join("tool"), b"tool").unwrap();
        symlink(&outside, install.join("link")).unwrap();

        let files = vec![file("tool", "bin/tool"), file("link/sub", "share/sub")];
        apply_file_layout(&files, &install, &install.join("tool")).unwrap();

        assert_eq!(fs::read(outside.join("sub/keep")).unwrap(), b"keep");
        assert!(!install.join("share/sub").exists());
    }

    #[test]
    fn layout_never_writes_through_a_link_it_placed() {
        use std::os::unix::fs::symlink;
        let root = tempdir().unwrap();
        let install = root.path().join("install");
        let outside = root.path().join("outside");
        fs::create_dir_all(&outside).unwrap();
        fs::create_dir_all(install.join("payload")).unwrap();
        fs::write(install.join("keep"), b"new").unwrap();
        symlink(&outside, install.join("payload/man")).unwrap();

        let files = vec![file("payload", "share"), file("keep", "share/man/keep")];
        assert!(apply_file_layout(&files, &install, &install.join("keep")).is_err());

        assert!(!outside.join("keep").exists());
        assert_eq!(fs::read(install.join("keep")).unwrap(), b"new");
        assert!(install.join("payload/man").is_symlink());
    }

    #[test]
    fn layout_refuses_overlapping_sources() {
        let root = tempdir().unwrap();
        let install = root.path().join("install");
        fs::create_dir_all(install.join("pkg/share")).unwrap();
        fs::write(install.join("pkg/share/x"), b"x").unwrap();

        for files in [
            vec![file("pkg/share", "share"), file("pkg/share/x", "bin/x")],
            vec![file("pkg/share/x", "bin/x"), file("pkg/share", "share")],
            vec![file("pkg/share", "share/a"), file("pkg/share", "share/b")],
        ] {
            assert!(apply_file_layout(&files, &install, &install.join("x")).is_err());
            assert_eq!(fs::read(install.join("pkg/share/x")).unwrap(), b"x");
        }
    }

    #[test]
    fn layout_never_replaces_what_an_earlier_entry_placed() {
        let root = tempdir().unwrap();
        let install = root.path().join("install");
        fs::create_dir_all(install.join("payload")).unwrap();
        fs::write(install.join("payload/config"), b"shipped").unwrap();
        fs::write(install.join("override"), b"override").unwrap();

        let files = vec![file("payload", "share"), file("override", "share/config")];
        assert!(apply_file_layout(&files, &install, &install.join("override")).is_err());

        assert_eq!(
            fs::read(install.join("payload/config")).unwrap(),
            b"shipped"
        );
        assert_eq!(fs::read(install.join("override")).unwrap(), b"override");
    }

    #[test]
    fn a_side_file_with_no_place_is_skipped() {
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path().join("bin")).unwrap();
        fs::write(dir.path().join("bin/tool"), b"tool").unwrap();

        install_side_files(&with_side_file("bin/tool/LICENSE", None), dir.path());

        assert_eq!(fs::read(dir.path().join("bin/tool")).unwrap(), b"tool");
    }

    #[test]
    fn a_directory_as_written_beats_a_stripped_file() {
        let root = tempdir().unwrap();
        let install = root.path().join("install");
        fs::create_dir_all(install.join("pkg/bin")).unwrap();
        fs::write(install.join("pkg/bin/tool"), b"tool").unwrap();
        fs::write(install.join("bin"), b"unrelated").unwrap();

        let files = vec![file("pkg/bin", "bin")];
        apply_file_layout(&files, &install, &install.join("bin")).unwrap();

        assert_eq!(fs::read(install.join("bin/tool")).unwrap(), b"tool");
    }

    #[test]
    fn a_side_file_never_replaces_a_directory() {
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path().join("share/licenses/keep")).unwrap();

        install_side_files(
            &with_side_file("share/licenses", Some("0".repeat(64))),
            dir.path(),
        );

        assert!(dir.path().join("share/licenses/keep").is_dir());
    }

    #[test]
    fn a_failed_layout_leaves_nothing_inside_what_it_restores() {
        let root = tempdir().unwrap();
        let install = root.path().join("install");
        fs::create_dir_all(install.join("payload")).unwrap();
        fs::write(install.join("payload/data"), b"data").unwrap();
        fs::write(install.join("tool"), b"tool").unwrap();
        fs::write(install.join("other"), b"other").unwrap();

        let mut tool = file("tool", "bin/tool");
        tool.alias = vec!["share/links/tool".to_string()];
        let mut bad = file("other", "bin/other");
        bad.env = vec!["bad".to_string()];
        let files = vec![
            file("payload", "share"),
            tool,
            file("tool", "share/tool"),
            file("tool", "share/deep/tool"),
            bad,
        ];
        assert!(apply_file_layout(&files, &install, &install.join("tool")).is_err());

        let mut left: Vec<_> = fs::read_dir(install.join("payload"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        left.sort();
        assert_eq!(left, ["data"]);
        assert_eq!(fs::read(install.join("tool")).unwrap(), b"tool");
        assert!(apply_file_layout(&files[..4], &install, &install.join("tool")).is_ok());
    }

    #[test]
    fn a_parent_that_cannot_be_made_leaves_nothing_behind() {
        let root = tempdir().unwrap();
        let install = root.path().join("install");
        fs::create_dir_all(install.join("payload")).unwrap();
        fs::write(install.join("payload/data"), b"data").unwrap();
        fs::write(install.join("tool"), b"tool").unwrap();

        let too_long = "x".repeat(300);
        let files = vec![
            file("payload", "share"),
            file("tool", &format!("share/new/{too_long}/tool")),
        ];
        assert!(apply_file_layout(&files, &install, &install.join("tool")).is_err());

        let left: Vec<_> = fs::read_dir(install.join("payload"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(left, ["data"]);
    }

    #[test]
    fn a_failed_layout_puts_everything_back() {
        let root = tempdir().unwrap();
        let install = root.path().join("install");
        fs::create_dir_all(install.join("pkg/share")).unwrap();
        fs::write(install.join("pkg/share/doc"), b"doc").unwrap();
        fs::write(install.join("pkg/tool"), b"tool").unwrap();

        let mut bad = file("pkg/tool", "bin/tool");
        bad.env = vec!["bad".to_string()];
        let files = vec![file("pkg/share", "share"), bad];
        assert!(apply_file_layout(&files, &install, &install.join("tool")).is_err());

        assert_eq!(fs::read(install.join("pkg/share/doc")).unwrap(), b"doc");
        assert_eq!(fs::read(install.join("pkg/tool")).unwrap(), b"tool");
    }
}
