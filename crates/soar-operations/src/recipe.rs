//! Installs packages that a `recipe` block in `soar.stav` declares.

use soar_config::{packages::ResolvedPackage, recipe::Recipe};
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
    let locked = pkg.locked.as_ref().filter(|_| !newest);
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
    let bsum = artifact
        .blake3
        .clone()
        .or_else(|| {
            locked
                .filter(|_| locked_url.as_deref() == Some(url.as_str()))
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

/// Returns the install of `package`, with the hooks and portable directories
/// of the recipe `at` the version it installs.
pub(crate) fn target(
    pkg: &ResolvedPackage,
    package: Package,
    at: &Recipe,
    existing: Option<InstalledPackage>,
) -> InstallTarget {
    let mut pkg = pkg.clone();
    pkg.hooks = at.hooks.clone();
    pkg.portable = at.portable.clone();
    crate::apply::create_install_target(&pkg, package, existing)
}

#[cfg(test)]
#[path = "recipe_tests.rs"]
mod tests;
