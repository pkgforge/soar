//! Installs packages that a `recipe` block in `soar.stav` declares.

use soar_config::{
    packages::{ResolvedPackage, SandboxConfig},
    recipe::Recipe,
};
use soar_core::{
    database::models::{InstalledPackage, Package},
    package::install::InstallTarget,
};
use soar_db::models::types::{PackageExtra, PackageFile};
use soar_recipe::{Arch, Format, index::file_mappings, resolve};

/// Returns what installs the recipe of `pkg` on this machine, and the recipe
/// at that version: the version the recipe names, else the one its lock
/// records, else the newest. With `newest`, the lock is passed over.
pub(crate) fn plan(
    pkg: &ResolvedPackage,
    recipe: &Recipe,
    newest: bool,
) -> Result<(Package, Recipe), String> {
    // A recipe that names its version has no newer one to find, so its lock
    // still says what that version downloads.
    let locked = pkg
        .locked
        .as_ref()
        .filter(|l| !newest || recipe.version.as_deref() == Some(l.version.as_str()));
    let mut release = None;
    let version = match (&recipe.version, locked) {
        (Some(version), _) => version.clone(),
        (None, Some(locked)) => locked.version.clone(),
        (None, None) => {
            let found = resolve::latest(&recipe.update)?;
            let version = found.version.clone();
            release = Some(found);
            version
        }
    };

    let at = recipe.at(&version).map_err(|e| e.to_string())?;
    let arch = Arch::from_platform(std::env::consts::ARCH)
        .ok_or_else(|| format!("recipes do not install on {}", std::env::consts::ARCH))?;
    let (label, artifact) = at.artifact(arch).map_err(|e| e.to_string())?;
    let locked_url = locked.and_then(|l| l.url.clone());
    let url = match (&artifact.url, &artifact.asset) {
        (Some(url), _) => url.clone(),
        (None, Some(glob)) => {
            match locked_url.clone() {
                Some(url) => url,
                None => {
                    let release = match release {
                        Some(release) => release,
                        None => resolve::release(&recipe.update, &version)?,
                    };
                    resolve::pick_asset(&release.assets, glob)
                        .map_err(|e| format!("artifact `{label}`: {e}"))?
                        .to_owned()
                }
            }
        }
        (None, None) => return Err(format!("artifact `{label}` has no `url` or `asset`")),
    };
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err(format!(
            "artifact `{label}` downloads `{url}`, which is not a web URL"
        ));
    }
    only_blake3(
        &format!("artifact `{label}`"),
        &artifact.blake3,
        &artifact.sha256,
    )?;
    // The lock's checksum holds for the download it records, also when an
    // update finds that same release again.
    let bsum = artifact
        .blake3
        .clone()
        .or_else(|| {
            pkg.locked
                .as_ref()
                .filter(|l| l.version == version && l.url.as_deref() == Some(url.as_str()))
                .and_then(|l| l.bsum.clone())
        })
        .map(|sum| sum.trim().to_ascii_lowercase());

    let files: Vec<PackageFile> = file_mappings(artifact)?
        .into_iter()
        .map(|f| {
            PackageFile {
                source: f.source,
                to: f.to,
                alias: f.alias,
                env: Vec::new(),
            }
        })
        .collect();
    let extra = at
        .extras
        .iter()
        .chain(&artifact.extras)
        .map(|(to, e)| {
            only_blake3(&format!("extra `{to}`"), &e.blake3, &e.sha256)?;
            let url = e.url.clone().ok_or_else(|| {
                format!("extra `{to}` needs a `url`, since soar does not pin `repo` and `path`")
            })?;
            Ok(PackageExtra {
                url,
                to: to.clone(),
                blake3: e.blake3.as_ref().map(|s| s.trim().to_ascii_lowercase()),
                sha256: e.sha256.clone(),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;

    let package = Package {
        repo_name: "local".to_owned(),
        pkg_name: pkg.name.clone(),
        pkg_type: artifact.format.map(|f| {
            match f {
                Format::Binary => "static",
                Format::Appimage => "appimage",
                Format::Onelf => "onelf",
            }
            .to_owned()
        }),
        version,
        download_url: url,
        bsum,
        size: artifact.size,
        description: at
            .description
            .clone()
            .unwrap_or_else(|| format!("Installed from the recipe {}", pkg.name)),
        homepages: (!at.homepage.is_empty()).then(|| at.homepage.clone()),
        files: (!files.is_empty()).then_some(files),
        extra: (!extra.is_empty()).then_some(extra),
        ..Default::default()
    };
    Ok((package, at))
}

/// Refuses a `sha256` without a `blake3` for `what`, since soar only checks
/// BLAKE3 checksums and would otherwise install it unchecked.
fn only_blake3(what: &str, blake3: &Option<String>, sha256: &Option<String>) -> Result<(), String> {
    if blake3.is_none() && sha256.is_some() {
        return Err(format!(
            "{what} gives only a `sha256`, which soar does not check; give its `blake3`"
        ));
    }
    Ok(())
}

/// Returns `pkg` with what the recipe `at` the version it installs says about
/// its hooks, portable directories, profile and sandbox.
pub(crate) fn at_version(pkg: &ResolvedPackage, at: &Recipe) -> ResolvedPackage {
    ResolvedPackage {
        hooks: at.hooks.clone(),
        portable: at.portable.clone(),
        profile: at.profile.clone().or_else(|| pkg.profile.clone()),
        sandbox: SandboxConfig::merge(pkg.sandbox.as_ref(), at.sandbox.as_ref()),
        ..pkg.clone()
    }
}

/// Returns the install of `package`, as the recipe `at` the version it
/// installs describes it.
pub(crate) fn target(
    pkg: &ResolvedPackage,
    package: Package,
    at: &Recipe,
    existing: Option<InstalledPackage>,
) -> InstallTarget {
    let mut target = crate::apply::create_install_target(&at_version(pkg, at), package, existing);
    // A recipe names the machine of each artifact it installs.
    target.skip_arch_check = true;
    target
}

#[cfg(test)]
#[path = "recipe_tests.rs"]
mod tests;
