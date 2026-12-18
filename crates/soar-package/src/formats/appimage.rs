//! AppImage format handling.

use std::{fs, path::Path};

use soar_utils::fs::read_file_signature;
use squishy::appimage::{AppImage, AppImageEntryKind};

use super::{
    PNG_MAGIC_BYTES,
    common::{link_icon, symlink_desktop_with_config},
};
use crate::{
    error::{ErrorContext, Result},
    traits::PackageExt,
};

/// Integrates an AppImage by extracting its embedded resources.
///
/// This function extracts icons, desktop files, and AppStream metadata from
/// an AppImage and sets up the appropriate symlinks for desktop integration.
///
/// # Arguments
///
/// * `install_dir` - Directory where the package is installed
/// * `file_path` - Path to the AppImage file
/// * `package` - Package metadata
/// * `has_icon` - Whether an icon was already found in the install directory
/// * `pkg_icon_name` - Managed name of the already-linked icon that matches this
///   package, if there is one
/// * `has_desktop` - Whether a desktop file was already found
/// * `linked_icon` - Set as soon as it links an icon, so a later failure
///   cannot hide the link
///
/// # Errors
///
/// Returns [`crate::error::PackageError`] if extraction or symlink creation fails.
#[allow(clippy::too_many_arguments)]
pub async fn integrate_appimage<P: AsRef<Path>, T: PackageExt>(
    install_dir: P,
    file_path: P,
    package: &T,
    has_icon: bool,
    pkg_icon_name: Option<&str>,
    has_desktop: bool,
    config: &soar_config::config::Config,
    linked_icon: &mut bool,
) -> Result<()> {
    if has_icon && has_desktop {
        return Ok(());
    }

    let install_dir = install_dir.as_ref();
    let pkg_name = package.pkg_name();
    let mut appimage = AppImage::new(None, &file_path, None)?;

    let desktop_path = match (!has_desktop)
        .then(|| appimage.find_desktop())
        .flatten()
        .filter(|entry| entry.kind == AppImageEntryKind::File)
    {
        Some(entry) => {
            let dest = format!("{}/{}.desktop", install_dir.display(), pkg_name);
            appimage.write_entry(&entry, &dest)?;
            let wm_class = entry
                .path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned());
            Some((dest, wm_class))
        }
        None => None,
    };

    let mut icon_name = pkg_icon_name;
    if !has_icon
        && let Some(entry) = appimage.find_icon()
        && entry.kind == AppImageEntryKind::File
    {
        let dest = format!("{}/{}.DirIcon", install_dir.display(), pkg_name);
        appimage.write_entry(&entry, &dest)?;

        let magic_bytes = read_file_signature(&dest, 8)?;
        let ext = if magic_bytes == PNG_MAGIC_BYTES {
            "png"
        } else {
            "svg"
        };
        let final_path = format!("{}/{}.{ext}", install_dir.display(), pkg_name);
        fs::rename(&dest, &final_path)
            .with_context(|| format!("renaming from {dest} to {final_path}"))?;

        if link_icon(
            install_dir,
            Path::new(&final_path),
            pkg_name,
            config.is_system(),
            linked_icon,
        )?
        .is_some()
        {
            icon_name = Some(pkg_name);
        }
    }

    if let Some((dest, wm_class)) = desktop_path {
        symlink_desktop_with_config(
            install_dir,
            dest,
            package,
            icon_name,
            wm_class.as_deref(),
            config,
        )?;
    }

    if let Some(entry) = appimage.find_appstream()
        && entry.kind == AppImageEntryKind::File
    {
        let file_name = if entry
            .path
            .file_name()
            .is_some_and(|name| name.to_string_lossy().contains("appdata"))
        {
            "appdata"
        } else {
            "metainfo"
        };
        let dest = format!("{}/{}.{file_name}.xml", install_dir.display(), pkg_name);
        appimage.write_entry(&entry, &dest)?;
    }
    Ok(())
}
