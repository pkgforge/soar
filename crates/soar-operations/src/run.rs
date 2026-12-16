use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
};

use soar_core::{
    SoarResult,
    database::models::Package,
    error::{ErrorContext, SoarError},
    package::{
        install::{apply_file_layout, mark_elfs_executable},
        query::PackageQuery,
    },
    utils::get_extract_dir,
};
use soar_db::repository::metadata::MetadataRepository;
use soar_dl::{download::Download, oci::OciDownload, types::OverwriteMode};
use soar_utils::{
    hash::{calculate_checksum, hash_string},
    lock::FileLock,
    path::is_safe_component,
    version::compare_versions,
};
use tracing::debug;

use crate::{
    AmbiguousPackage, PrepareRunResult, RunResult, SoarContext,
    progress::{create_progress_bridge, next_op_id},
};

/// Resolve a package and download it to the cache if needed.
///
/// Returns [`PrepareRunResult::Ready`] with the path to the cached binary,
/// or [`PrepareRunResult::Ambiguous`] if multiple candidates match.
pub async fn prepare_run(
    ctx: &SoarContext,
    package_name: &str,
    repo_name: Option<&str>,
    pkg_id: Option<&str>,
    no_verify: bool,
) -> SoarResult<PrepareRunResult> {
    debug!(package_name = package_name, "preparing run");
    let config = ctx.config();
    let cache_bin = config.get_cache_path()?.join("bin");

    let query = PackageQuery::try_from(package_name)?;
    let package_name = query.name.as_deref().unwrap_or(package_name);
    let repo_name = query.repo_name.as_deref().or(repo_name);
    let pkg_id = query.pkg_id.as_deref().or(pkg_id);
    let family = query.family.as_deref();
    let version = query.version.as_deref();

    let metadata_mgr = ctx.metadata_manager().await?;

    let packages: Vec<Package> = if let Some(repo_name) = repo_name {
        metadata_mgr
            .query_repo(repo_name, |conn| {
                MetadataRepository::find_filtered(
                    conn,
                    Some(package_name),
                    pkg_id,
                    family,
                    version,
                    None,
                    None,
                )
            })?
            .unwrap_or_default()
            .into_iter()
            .map(|p| {
                let mut pkg: Package = p.into();
                pkg.repo_name = repo_name.to_string();
                pkg
            })
            .collect()
    } else {
        metadata_mgr.query_all_flat(|repo_name, conn| {
            let pkgs = MetadataRepository::find_filtered(
                conn,
                Some(package_name),
                pkg_id,
                family,
                version,
                None,
                None,
            )?;
            Ok(pkgs
                .into_iter()
                .map(|p| {
                    let mut pkg: Package = p.into();
                    pkg.repo_name = repo_name.to_string();
                    pkg
                })
                .collect())
        })?
    };

    let mut packages: Vec<Package> = if let Some(version) = version {
        packages
            .into_iter()
            .filter(|p| p.has_version(version))
            .collect()
    } else {
        packages
    };

    match packages.len() {
        0 => return Err(SoarError::PackageNotFound(package_name.to_string())),
        1 => {}
        _ => {
            // Several versions of one package are not a choice to put to the
            // caller: running a command means running the current one, unless
            // an explicit @version says otherwise.
            let identity = |p: &Package| {
                (
                    p.pkg_name.clone(),
                    p.pkg_id.clone(),
                    p.pkg_family.clone(),
                    p.repo_name.clone(),
                )
            };
            let first = identity(&packages[0]);
            if packages.iter().all(|p| identity(p) == first) {
                let newest = packages
                    .into_iter()
                    .max_by(|a, b| compare_versions(&a.version, &b.version))
                    .unwrap();
                packages = vec![newest];
            } else {
                return Ok(PrepareRunResult::Ambiguous(AmbiguousPackage {
                    query: package_name.to_string(),
                    candidates: packages,
                    version: version.map(str::to_owned),
                }));
            }
        }
    }

    let package = packages.into_iter().next().unwrap().resolve(version);

    // Metadata names interpolate into the cache directory below.
    if !is_safe_component(&package.pkg_name) || !is_safe_component(&package.version) {
        return Err(SoarError::Custom(format!(
            "Refusing to run {}: package name or version is not a valid path component",
            package.pkg_name
        )));
    }

    // Named like an install. A package that published a checksum is keyed by
    // it, so identical content is shared and different content never is;
    // without one the key is the identity the package was resolved from,
    // repository included.
    let suffix = package
        .bsum
        .as_deref()
        .filter(|s| s.len() >= 12)
        .map(|s| s[..12].to_string())
        .unwrap_or_else(|| {
            let source = package
                .pkg_id
                .as_deref()
                .or(package.ghcr_pkg.as_deref())
                .unwrap_or(package.download_url.as_str());
            hash_string(&format!(
                "{}:{}:{}:{}:{}",
                package.repo_name,
                package.pkg_family.as_deref().unwrap_or_default(),
                package.pkg_name,
                package.version,
                source
            ))[..12]
                .to_string()
        });
    let entry = format!("{}-{}-{}", package.pkg_name, package.version, suffix);
    let cache_dir = cache_bin.join(&entry);
    let output_path = cache_dir.join(&package.pkg_name);

    // Refuse to execute a package whose integrity cannot be checked. OCI
    // artifacts are digest-verified during download, so they are exempt.
    if !no_verify && package.bsum.is_none() && package.ghcr_blob.is_none() {
        return Err(SoarError::Custom(format!(
            "Refusing to run {}: no checksum to verify integrity (use --no-verify to override)",
            package.pkg_name
        )));
    }

    let _lock = FileLock::acquire(&format!("run-{}", hash_string(&entry)))
        .map_err(|err| SoarError::Custom(format!("locking the cache of {entry}: {err}")))?;

    // A laid-out package keeps its binary, not the artifact it came from, so a
    // cache hit is that binary. Where the binary is the artifact itself the
    // published checksum still describes it, and a cache entry is only reused
    // once it matches; a binary taken out of an archive has no checksum of its
    // own, and the content-addressed directory is what stands in for one.
    // An env-declaring bin file runs through its wrapper; the real file
    // stays the verification target since the checksum describes it.
    let exec_path = |f: &soar_db::models::types::PackageFile| {
        let real = cache_dir.join(&f.to);
        if f.env.is_empty() {
            return real;
        }
        let wrapper =
            f.to.strip_prefix("bin/")
                .map(|name| cache_dir.join(".wrappers").join(name));
        wrapper.filter(|w| w.exists()).unwrap_or(real)
    };
    let laid_out = package.files.as_deref().and_then(|files| {
        files.iter().find_map(|f| {
            f.to.strip_prefix("bin/")
                // `bin/..` holds no slash; only a safe component joins.
                .filter(|rest| is_safe_component(rest))
                .map(|_| (cache_dir.join(&f.to), f.source.is_empty()))
        })
    });
    if let Some((binary, is_artifact)) = laid_out.as_ref().filter(|(p, _)| p.exists()) {
        let verified = match package.bsum {
            Some(ref bsum) if *is_artifact && !no_verify => {
                let matches = calculate_checksum(binary)? == *bsum;
                if !matches {
                    debug!(
                        package = %package.pkg_name,
                        "cached binary checksum mismatch; re-downloading"
                    );
                    fs::remove_dir_all(&cache_dir).ok();
                }
                matches
            }
            _ => true,
        };
        if verified {
            let path = package
                .files
                .as_deref()
                .and_then(|files| {
                    files.iter().find(|f| {
                        f.to.strip_prefix("bin/").is_some_and(is_safe_component)
                            && cache_dir.join(&f.to) == *binary
                    })
                })
                .map(exec_path)
                .unwrap_or_else(|| binary.clone());
            return Ok(PrepareRunResult::Ready {
                path,
                downloaded: false,
            });
        }
    }

    let laid_out = package.files.as_deref().is_some_and(|f| !f.is_empty());
    let marker = extracted_marker(&cache_dir);
    if output_path.is_file() {
        let marker = (!laid_out).then_some(marker.as_path());
        if cached_binary_is_valid(&output_path, marker, package.bsum.as_deref(), no_verify)? {
            return Ok(PrepareRunResult::Ready {
                path: output_path,
                downloaded: false,
            });
        }
        debug!(
            package = %package.pkg_name,
            "cached binary checksum mismatch; re-downloading"
        );
        fs::remove_file(&output_path).ok();
    }
    fs::remove_file(&marker).ok();

    if output_path.is_dir() {
        fs::remove_dir_all(&cache_dir).ok();
    }
    fs::create_dir_all(&cache_dir)
        .with_context(|| format!("creating directory {}", cache_dir.display()))?;

    let op_id = next_op_id();
    let progress_callback =
        create_progress_bridge(ctx.events().clone(), op_id, package.pkg_name.clone());

    let from_archive = download_to_cache(
        &package,
        &output_path,
        &cache_dir,
        no_verify,
        config.download_concurrency.unwrap_or(8),
        progress_callback,
    )?;
    mark_elfs_executable(&cache_dir);

    if let Some(bsum) = package.bsum.as_deref()
        && from_archive
        && !laid_out
        && !no_verify
        && output_path.is_file()
    {
        fs::write(
            &marker,
            extracted_record(bsum, &calculate_checksum(&output_path)?),
        )
        .ok();
    }

    // The artifact may be an archive, in which case the thing to execute is
    // wherever the package says it is rather than the download itself.
    if let Some(files) = package.files.as_deref().filter(|f| !f.is_empty()) {
        apply_file_layout(files, &cache_dir, &output_path)?;
        if let Some(path) = files.iter().find_map(|f| {
            f.to.strip_prefix("bin/")
                .filter(|rest| is_safe_component(rest))
                .map(|_| exec_path(f))
        }) && path.exists()
        {
            return Ok(PrepareRunResult::Ready {
                path,
                downloaded: true,
            });
        }
    }

    Ok(PrepareRunResult::Ready {
        path: output_path,
        downloaded: true,
    })
}

/// The file next to `cache_dir` that holds the checksum of the binary a
/// verified archive gave. It lies outside the directory, so an archive cannot
/// supply it. A hash names it, so a long directory name still fits.
fn extracted_marker(cache_dir: &Path) -> PathBuf {
    let name = cache_dir.file_name().unwrap_or_default().to_string_lossy();
    cache_dir.with_file_name(format!(".{}.extracted", hash_string(&name)))
}

/// The content of an extracted marker: the checksum of the archive and that of
/// the binary it gave.
fn extracted_record(bsum: &str, checksum: &str) -> String {
    format!("{bsum} {checksum}")
}

/// Whether the cached binary at `binary` can run without a new download.
///
/// A binary that is the download itself must match the published checksum.
/// A binary taken out of a verified archive must match the record in
/// `marker`, written at extraction for the same archive checksum.
fn cached_binary_is_valid(
    binary: &Path,
    marker: Option<&Path>,
    bsum: Option<&str>,
    no_verify: bool,
) -> SoarResult<bool> {
    let Some(bsum) = bsum.filter(|_| !no_verify) else {
        return Ok(true);
    };
    let checksum = calculate_checksum(binary)?;
    let recorded = marker.and_then(|marker| fs::read_to_string(marker).ok());
    Ok(checksum == bsum || recorded.is_some_and(|r| r == extracted_record(bsum, &checksum)))
}

/// Execute a binary with the given arguments.
pub fn execute_binary(path: &Path, args: &[String]) -> SoarResult<RunResult> {
    debug!(path = %path.display(), args = ?args, "executing binary");

    let status = Command::new(path)
        .args(args)
        .status()
        .with_context(|| format!("executing command {}", path.display()))?;

    Ok(RunResult {
        exit_code: status.code().unwrap_or(-1),
    })
}

fn download_to_cache(
    package: &Package,
    output_path: &Path,
    cache_bin: &Path,
    no_verify: bool,
    connections: usize,
    progress_callback: Arc<dyn Fn(soar_dl::types::Progress) + Send + Sync>,
) -> SoarResult<bool> {
    if let Some(ref url) = package.ghcr_blob {
        let cb = progress_callback.clone();
        let mut dl = OciDownload::new(url.as_str())
            .connections(connections)
            .output(output_path.to_string_lossy())
            .overwrite(OverwriteMode::Force);
        dl = dl.progress(move |p| {
            cb(p);
        });
        dl.execute()?;
    } else {
        let extract_dir = get_extract_dir(cache_bin);
        if let Err(err) = fs::remove_dir_all(&extract_dir)
            && err.kind() != std::io::ErrorKind::NotFound
        {
            return Err(err).with_context(|| format!("removing {}", extract_dir.display()));
        }
        let cb = progress_callback.clone();
        let mut dl = Download::new(&package.download_url)
            .connections(connections)
            .output(output_path.to_string_lossy())
            .overwrite(OverwriteMode::Force)
            .extract(true)
            .extract_to(&extract_dir);
        if !no_verify && let Some(ref bsum) = package.bsum {
            dl = dl.checksum(bsum.clone());
        }
        dl = dl.progress(move |p| {
            cb(p);
        });

        let file_name = dl.execute()?;
        if extract_dir.exists() {
            fs::remove_file(&file_name).ok();

            let mut extracted = Vec::new();
            for entry in fs::read_dir(&extract_dir)
                .with_context(|| format!("reading {} directory", extract_dir.display()))?
            {
                let entry = entry.with_context(|| {
                    format!("reading entry from directory {}", extract_dir.display())
                })?;
                let from = entry.path();
                let to = cache_bin.join(entry.file_name());
                fs::rename(&from, &to)
                    .with_context(|| format!("renaming {} to {}", from.display(), to.display()))?;
                extracted.push(to);
            }

            fs::remove_dir_all(&extract_dir).ok();

            if let [root] = extracted.as_slice()
                && root.is_dir()
            {
                extracted = promote_root(root, cache_bin)?;
            }

            if extracted.is_empty() {
                return Err(SoarError::Custom(format!(
                    "Archive contained no files for '{}'",
                    output_path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                )));
            }

            let laid_out = package.files.as_deref().is_some_and(|f| !f.is_empty());
            if !output_path.exists() && !laid_out {
                if extracted.len() == 1 {
                    // Single extracted file didn't match the package name; rename it.
                    fs::rename(&extracted[0], output_path).with_context(|| {
                        format!(
                            "renaming {} to {}",
                            extracted[0].display(),
                            output_path.display()
                        )
                    })?;
                } else if extracted.len() > 1 {
                    return Err(SoarError::Custom(format!(
                        "Archive extracted {} files but none matched '{}'. Extracted: {}",
                        extracted.len(),
                        output_path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy(),
                        extracted
                            .iter()
                            .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
                            .collect::<Vec<_>>()
                            .join(", ")
                    )));
                }
            }
            return Ok(true);
        }
    }

    Ok(false)
}

/// Moves the contents of `root` into `dir`, which holds it, and returns their
/// new paths. An install promotes the single directory that an archive
/// conventionally wraps everything in, and the file layout expects the same.
fn promote_root(root: &Path, dir: &Path) -> SoarResult<Vec<PathBuf>> {
    if let Ok(meta) = fs::symlink_metadata(root) {
        let mode = meta.permissions().mode();
        if mode & 0o200 == 0 {
            fs::set_permissions(root, fs::Permissions::from_mode(mode | 0o200)).ok();
        }
    }
    let staged = dir.join(".soar_extract_root");
    fs::remove_dir_all(&staged).ok();
    fs::rename(root, &staged)
        .with_context(|| format!("staging {} for promotion", root.display()))?;

    let mut promoted = Vec::new();
    for entry in
        fs::read_dir(&staged).with_context(|| format!("reading {} directory", staged.display()))?
    {
        let from = entry
            .with_context(|| format!("reading entry from directory {}", staged.display()))?
            .path();
        let to = dir.join(from.file_name().unwrap_or_default());
        fs::rename(&from, &to)
            .with_context(|| format!("moving {} to {}", from.display(), to.display()))?;
        promoted.push(to);
    }
    fs::remove_dir_all(&staged).ok();
    Ok(promoted)
}

#[cfg(test)]
#[path = "run_tests.rs"]
mod tests;
