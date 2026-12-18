//! Common package integration utilities.
//!
//! This module provides functions for desktop integration including
//! icon handling, desktop file creation, and portable directory setup.

use std::{
    collections::HashSet,
    env,
    ffi::OsStr,
    fs::{self, File},
    io::{BufReader, BufWriter, ErrorKind, Write},
    path::{Component, Path, PathBuf},
    sync::LazyLock,
    time::SystemTime,
};

use image::{DynamicImage, GenericImageView, imageops::FilterType};
use regex::Regex;
use soar_config::config::get_config;
use soar_utils::{
    fs::{create_symlink, refresh_icon_theme, walk_dir},
    path::{icons_dir, is_safe_component},
};
use tracing::{debug, trace, warn};

use super::{
    PackageFormat, appimage::integrate_appimage, get_file_type, onelf::integrate_onelf,
    wrappe::stage_wrappe_portable_dir,
};
use crate::{
    error::{ErrorContext, PackageError, Result},
    traits::PackageExt,
};

/// The desktop entry keys whose values soar rewrites to point at its own links.
static DESKTOP_FIELDS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?m)^(Icon|Exec|TryExec)=(.*)").expect("valid pattern"));

/// Supported icon dimensions for desktop integration.
const SUPPORTED_DIMENSIONS: &[(u32, u32)] = &[
    (16, 16),
    (24, 24),
    (32, 32),
    (48, 48),
    (64, 64),
    (72, 72),
    (80, 80),
    (96, 96),
    (128, 128),
    (192, 192),
    (256, 256),
    (512, 512),
];

fn find_nearest_supported_dimension(width: u32, height: u32) -> (u32, u32) {
    SUPPORTED_DIMENSIONS
        .iter()
        .min_by_key(|&&(w, h)| {
            let width_diff = (w as i32 - width as i32).abs();
            let height_diff = (h as i32 - height as i32).abs();
            width_diff + height_diff
        })
        .cloned()
        .unwrap_or((width, height))
}

fn normalize_image(image: DynamicImage) -> DynamicImage {
    let (width, height) = image.dimensions();
    let (new_width, new_height) = find_nearest_supported_dimension(width, height);

    if (width, height) != (new_width, new_height) {
        image.resize(new_width, new_height, FilterType::Lanczos3)
    } else {
        image
    }
}

/// The name soar gives the icon it links for the file named `stem` in an
/// install of `pkg_name`.
///
/// The package name keeps the icon apart from the icons of every other
/// package, and the stem keeps apart the icons of one package. The icon an
/// AppImage or onelf binary ships is stored under the package name, so it is
/// named after the package alone, as its desktop entry is.
pub(crate) fn managed_icon_name(pkg_name: &str, stem: &str) -> String {
    if stem == pkg_name {
        pkg_name.to_string()
    } else {
        format!("{pkg_name}-{stem}")
    }
}

/// Whether the icon link at `link` may be pointed at `source`, an icon in
/// `install_dir` of `pkg_name`.
///
/// A link that leads nowhere, or into this install, is replaced. So is a link
/// to a file of the same name in another version of the package, which lives
/// beside this install in a directory named `{pkg_name}-...`. A link anywhere
/// else belongs to another package and is kept.
fn may_replace_icon_link(link: &Path, source: &Path, install_dir: &Path, pkg_name: &str) -> bool {
    let Ok(target) = fs::read_link(link) else {
        return false;
    };
    match fs::metadata(link) {
        Ok(_) => {}
        Err(err) if err.kind() == ErrorKind::NotFound => return true,
        Err(_) => return false,
    }
    let Some(inside) = install_dir
        .parent()
        .and_then(|root| target.strip_prefix(root).ok())
    else {
        return false;
    };
    if !inside
        .components()
        .all(|c| matches!(c, Component::Normal(_)))
    {
        return false;
    }
    let Some(Component::Normal(dir)) = inside.components().next() else {
        return false;
    };
    dir == install_dir.file_name().unwrap_or_default()
        || (target.file_name() == source.file_name()
            && dir
                .to_str()
                .and_then(|name| name.strip_prefix(pkg_name))
                .is_some_and(|rest| rest.starts_with('-')))
}

/// Links an icon as [`symlink_icon_with_mode`] does, and sets `changed`
/// when the icon theme may have changed. A failure counts, since replacing
/// a link removes the old one first.
pub(crate) fn link_icon(
    install_dir: &Path,
    real_path: &Path,
    pkg_name: &str,
    system_mode: bool,
    changed: &mut bool,
) -> Result<Option<PathBuf>> {
    let linked = symlink_icon_with_mode(install_dir, real_path, pkg_name, system_mode);
    *changed |= linked.as_ref().map_or(true, Option::is_some);
    linked
}

/// Links an icon of a package into the icons directory.
///
/// A raster icon is normalized to a supported dimension and linked as
/// `hicolor/{W}x{H}/apps/{name}-soar.{ext}`, and an SVG as
/// `hicolor/scalable/apps/{name}-soar.svg`, under
/// `~/.local/share/icons`, or `/usr/local/share/icons` in system mode. The
/// name comes from [`managed_icon_name`], and the `-soar` suffix marks the
/// link as soar-managed. A file soar does not own, or a link into another
/// package, is left where it is.
///
/// # Arguments
///
/// * `install_dir` - Directory the package is installed in
/// * `real_path` - Path to the icon file inside `install_dir`
/// * `pkg_name` - Name of the package
/// * `system_mode` - Whether to link into the system icons directory
///
/// # Returns
///
/// The path to the link, or `None` when something else holds its place or
/// the name is too long for a file.
///
/// # Errors
///
/// Returns [`PackageError`] if the icon name is not a single safe path
/// component, if `real_path` is not a regular file, or if image processing
/// or symlink creation fails.
pub fn symlink_icon_with_mode<P: AsRef<Path>>(
    install_dir: &Path,
    real_path: P,
    pkg_name: &str,
    system_mode: bool,
) -> Result<Option<PathBuf>> {
    let real_path = real_path.as_ref();
    let stem = real_path
        .file_stem()
        .ok_or_else(|| {
            PackageError::Custom(format!(
                "cannot determine icon name for path: {}",
                real_path.display()
            ))
        })?
        .to_string_lossy();
    let icon_name = managed_icon_name(pkg_name, &stem);
    // The name is interpolated into a path under the icons directory, so
    // `/` or `..` in it would land the symlink outside it.
    if !is_safe_component(&icon_name) {
        return Err(PackageError::Custom(format!(
            "refusing to create icon symlink with unsafe name: {icon_name}"
        )));
    }
    trace!(path = %real_path.display(), icon_name = icon_name, "creating icon symlink");
    // The source comes from package content; only a regular file is
    // integrated, so a shipped symlink is never followed out of the tree.
    let meta = fs::symlink_metadata(real_path)
        .with_context(|| format!("reading metadata of {}", real_path.display()))?;
    if !meta.is_file() {
        return Err(PackageError::Custom(format!(
            "refusing to integrate icon that is not a regular file: {}",
            real_path.display()
        )));
    }
    let ext = real_path.extension();
    let link_name = format!(
        "{icon_name}-soar.{}",
        ext.unwrap_or_default().to_string_lossy()
    );
    if link_name.len() > 255 {
        warn!(icon = %real_path.display(), "not linking an icon whose name is too long for a file");
        return Ok(None);
    }

    let size_dir = if ext == Some(OsStr::new("svg")) {
        "scalable".to_string()
    } else {
        let image = image::open(real_path)?;
        let (orig_w, orig_h) = image.dimensions();

        let normalized_image = normalize_image(image);
        let (w, h) = normalized_image.dimensions();

        if (w, h) != (orig_w, orig_h) {
            // Rename over the original so a failure never leaves a
            // half-written icon behind.
            let tmp = real_path.with_extension(format!(
                "soar-tmp.{}",
                ext.unwrap_or_default().to_string_lossy()
            ));
            if let Err(err) = normalized_image.save(&tmp) {
                fs::remove_file(&tmp).ok();
                return Err(err.into());
            }
            if let Err(err) = fs::rename(&tmp, real_path)
                .with_context(|| format!("replacing icon at {}", real_path.display()))
            {
                fs::remove_file(&tmp).ok();
                return Err(err);
            }
        }

        format!("{w}x{h}")
    };

    let final_path = icons_dir(system_mode)
        .join(size_dir)
        .join("apps")
        .join(link_name);

    if let Ok(meta) = fs::symlink_metadata(&final_path)
        && (!meta.file_type().is_symlink()
            || !may_replace_icon_link(&final_path, real_path, install_dir, pkg_name))
    {
        warn!(path = %final_path.display(), "leaving an icon soar does not own for {pkg_name}");
        return Ok(None);
    }

    create_symlink(real_path, &final_path)?;
    debug!(icon = %final_path.display(), "icon symlink created");
    Ok(Some(final_path))
}

/// An `Exec` or `TryExec` line pointed at the command as installed.
///
/// The arguments the entry carried are kept after it. With none to keep,
/// nothing follows the command: a launcher reading the line whole would take
/// a trailing space as part of the command and fail to find it.
fn exec_line(field: &str, old: &str, command: &str) -> String {
    if old.contains("{{pkg_path}}") {
        return format!("{field}={}", old.replace("{{pkg_path}}", command));
    }

    let args: Vec<&str> = old.split_whitespace().skip(1).collect();
    if args.is_empty() {
        format!("{field}={command}")
    } else {
        format!("{field}={command} {}", args.join(" "))
    }
}

/// The command a desktop entry's `Exec` or `TryExec` is rewritten to.
///
/// When the entry named one of the package's own commands, an entrypoint
/// alias rather than the default, that alias is kept: under the shared bin
/// directory if soar linked it there, else beside the binary in the install
/// directory. This is how a GUI entry keeps launching the GUI instead of the
/// package's default command. A command given by path is matched on its
/// file name alone, so a system path never stands in for the package's own
/// command and an entry soar already rewrote keeps its alias. Anything else
/// falls back to the package binary.
fn desktop_command(install_dir: &Path, old: &str, bin_path: &str, pkg_name: &str) -> String {
    if let Some(name) = old
        .split_whitespace()
        .next()
        .and_then(|command| Path::new(command).file_name())
        && name != pkg_name
    {
        let shared = Path::new(bin_path).join(name);
        if let (Ok(dir), Ok(resolved)) = (fs::canonicalize(install_dir), fs::canonicalize(&shared))
            && resolved.starts_with(&dir)
        {
            return shared.display().to_string();
        }
        let sibling = install_dir.join("bin").join(name);
        if sibling
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() || m.file_type().is_symlink())
        {
            return sibling.display().to_string();
        }
    }
    format!("{bin_path}/{pkg_name}")
}

/// Adds `StartupWMClass={class}` to the `[Desktop Entry]` group of `content`
/// when the group has none. A class that a desktop entry cannot hold as it
/// is leaves `content` unchanged.
pub(crate) fn with_wm_class(content: &str, class: &str) -> String {
    // A parser drops the spaces around a value, so such a class cannot be
    // written as it is.
    if class.is_empty()
        || class.trim() != class
        || class.contains(|c: char| c.is_control() || c == '\\')
    {
        return content.to_owned();
    }
    let lines: Vec<&str> = content.split_inclusive('\n').collect();
    let Some(start) = lines
        .iter()
        .position(|line| line.trim() == "[Desktop Entry]")
    else {
        return content.to_owned();
    };
    let end = lines[start + 1..]
        .iter()
        .position(|line| line.trim_start().starts_with('['))
        .map_or(lines.len(), |i| start + 1 + i);
    let group = &lines[start + 1..end];
    if group.iter().any(|line| {
        line.split_once('=')
            .is_some_and(|(key, _)| key.trim() == "StartupWMClass")
    }) {
        return content.to_owned();
    }
    let last = group
        .iter()
        .rposition(|line| !line.trim().is_empty())
        .map_or(start, |i| start + 1 + i);

    let mut out = String::with_capacity(content.len() + class.len() + 16);
    for (i, line) in lines.iter().enumerate() {
        out.push_str(line);
        if i == last {
            if !line.ends_with('\n') {
                out.push('\n');
            }
            out.push_str("StartupWMClass=");
            out.push_str(class);
            out.push('\n');
        }
    }
    out
}

/// Creates a symlink for a desktop file with modified fields.
///
/// Updates the Exec and TryExec fields in the desktop file to point to the
/// installed package, then creates a symlink in the applications directory.
/// When the entry named one of the package's own commands, the rewrite keeps
/// that command instead of the default. The Icon field is rewritten to the
/// soar-managed icon only when the package ships a matching icon
/// (`icon_name`); otherwise it is left untouched so that references to
/// generic system icons keep working.
///
/// Soar links the entry under a new name. A desktop that finds no
/// `StartupWMClass` in an entry matches a window to it by its file name, so
/// an entry without one gets `StartupWMClass` set to its upstream name
/// (`wm_class`).
///
/// # Arguments
///
/// * `install_dir` - Directory the package is installed in; its `bin` holds
///   the command aliases an entry may refer to
/// * `real_path` - Path to the desktop file
/// * `package` - Package metadata
/// * `icon_name` - Name of the soar-managed icon for this desktop file, if the
///   package ships one
/// * `wm_class` - The file name of the entry upstream, without `.desktop`, if
///   it is known
///
/// # Returns
///
/// The path to the created symlink.
///
/// # Errors
///
/// Returns [`PackageError`] if the desktop file name cannot be determined
/// from `real_path`, if `real_path` is not a regular file, or if file
/// operations fail.
pub fn symlink_desktop_with_config<P: AsRef<Path>, Q: AsRef<Path>, T: PackageExt>(
    install_dir: P,
    real_path: Q,
    package: &T,
    icon_name: Option<&str>,
    wm_class: Option<&str>,
    config: &soar_config::config::Config,
) -> Result<PathBuf> {
    let pkg_name = package.pkg_name();
    let real_path = real_path.as_ref();
    let install_dir = install_dir.as_ref();
    trace!(path = %real_path.display(), pkg_name = pkg_name, "creating desktop file symlink");
    // A path with no file name is an error, never a panic.
    let file_name = real_path.file_stem().ok_or_else(|| {
        PackageError::Custom(format!(
            "cannot determine desktop file name for path: {}",
            real_path.display()
        ))
    })?;
    // Only a regular file is rewritten, so a shipped symlink is never
    // followed and truncated.
    let meta = fs::symlink_metadata(real_path)
        .with_context(|| format!("reading metadata of {}", real_path.display()))?;
    if !meta.is_file() {
        return Err(PackageError::Custom(format!(
            "refusing to integrate desktop entry that is not a regular file: {}",
            real_path.display()
        )));
    }
    let content = fs::read_to_string(real_path)
        .with_context(|| format!("reading content of desktop file: {}", real_path.display()))?;

    let bin_path = config.get_bin_path()?;

    let final_content = {
        DESKTOP_FIELDS
            .replace_all(&content, |caps: &regex::Captures| {
                match &caps[1] {
                    "Icon" => {
                        match icon_name {
                            Some(icon_name) => format!("Icon={icon_name}-soar"),
                            None => caps[0].to_string(),
                        }
                    }
                    "Exec" | "TryExec" => {
                        let command = desktop_command(
                            install_dir,
                            &caps[2],
                            &bin_path.display().to_string(),
                            pkg_name,
                        );
                        exec_line(&caps[1], &caps[2], &command)
                    }
                    _ => unreachable!(),
                }
            })
            .to_string()
    };
    let final_content = match wm_class {
        Some(class) => with_wm_class(&final_content, class),
        None => final_content,
    };

    // Rewrite beside the original and rename over it; the temp name keeps
    // no `.desktop` suffix so a failed run is not picked up as an entry.
    let tmp = real_path.with_extension("soar-tmp");
    let rewrite = (|| -> Result<()> {
        let mut writer = BufWriter::new(
            File::create(&tmp)
                .with_context(|| format!("creating temporary desktop file {}", tmp.display()))?,
        );
        writer
            .write_all(final_content.as_bytes())
            .with_context(|| format!("writing desktop file to {}", tmp.display()))?;
        writer
            .flush()
            .with_context(|| format!("writing desktop file to {}", tmp.display()))?;
        Ok(())
    })();
    if let Err(err) = rewrite {
        fs::remove_file(&tmp).ok();
        return Err(err);
    }
    if let Err(err) = fs::rename(&tmp, real_path)
        .with_context(|| format!("replacing desktop file {}", real_path.display()))
    {
        fs::remove_file(&tmp).ok();
        return Err(err);
    }

    let final_path = config
        .get_desktop_path()?
        .join(format!("{}-soar.desktop", file_name.to_string_lossy()));

    // A stranger's file under a managed name is left alone; only a link is
    // ever replaced.
    if let Ok(meta) = fs::symlink_metadata(&final_path)
        && !meta.file_type().is_symlink()
    {
        warn!(path = %final_path.display(), "leaving a file soar does not own");
        return Ok(final_path);
    }

    create_symlink(real_path, &final_path)?;
    debug!(desktop = %final_path.display(), "desktop file symlink created");
    Ok(final_path)
}

struct PortableLink {
    path: PathBuf,
    target: PathBuf,
    previous: Option<PathBuf>,
}

impl PortableLink {
    // Never replace something else that has taken the link's place.
    fn restore_previous(&self) {
        if let Some(previous) = &self.previous
            && let Err(err) = std::os::unix::fs::symlink(previous, &self.path)
            && err.kind() != ErrorKind::AlreadyExists
        {
            warn!(
                "could not restore portable link {}: {err}",
                self.path.display()
            );
        }
    }
}

fn portable_link_target(path: &Path) -> Result<Option<PathBuf>> {
    match fs::read_link(path) {
        Ok(target) => Ok(Some(target)),
        Err(err) if matches!(err.kind(), ErrorKind::NotFound | ErrorKind::InvalidInput) => Ok(None),
        Err(err) => Err(err).with_context(|| format!("reading portable link {}", path.display())),
    }
}

/// Portable links from an install that has not yet been recorded. Dropping
/// this guard rolls back just those links, never their data directories.
#[must_use = "keep the links once the installation is recorded"]
#[derive(Default)]
pub struct PendingPortableLinks(Vec<PortableLink>);

impl PendingPortableLinks {
    /// Leave these links in place for the recorded package.
    pub fn keep(mut self) {
        self.0.clear();
    }

    pub(super) fn create(
        &mut self,
        base: &Path,
        path: &Path,
        pkg_name: &str,
        extension: &str,
    ) -> Result<()> {
        let target = portable_directory(base, pkg_name, extension)?;
        let previous = portable_link_target(path)?;
        if previous
            .as_ref()
            .is_some_and(|p| p.as_os_str() == target.as_os_str())
        {
            return Ok(());
        }
        let link = PortableLink {
            path: path.to_path_buf(),
            target,
            previous,
        };
        if let Err(err) = create_symlink(&link.target, path) {
            // The old link may already have been unlinked.
            link.restore_previous();
            return Err(err.into());
        }
        self.0.push(link);
        Ok(())
    }
}

impl Drop for PendingPortableLinks {
    fn drop(&mut self) {
        for link in self.0.iter().rev() {
            match portable_link_target(&link.path) {
                Ok(Some(target)) if target.as_os_str() != link.target.as_os_str() => continue,
                Ok(Some(_)) => {
                    if let Err(err) = fs::remove_file(&link.path)
                        && err.kind() != ErrorKind::NotFound
                    {
                        warn!(
                            "could not remove portable link {}: {err}",
                            link.path.display()
                        );
                        continue;
                    }
                }
                Ok(None) => {}
                Err(err) => {
                    warn!("could not check portable link for rollback: {err}");
                    continue;
                }
            }
            link.restore_previous();
        }
    }
}

/// Creates a portable link for package data directories.
///
/// # Arguments
///
/// * `portable_path` - Base path for portable data
/// * `real_path` - Path to link to
/// * `pkg_name` - Package name
/// * `extension` - Extension for the portable directory (e.g., "home", "config")
///
/// # Errors
///
/// Returns [`PackageError`] if `pkg_name` is not a single safe path
/// component, or if directory creation or symlink fails.
pub fn create_portable_link<P: AsRef<Path>>(
    portable_path: P,
    real_path: P,
    pkg_name: &str,
    extension: &str,
) -> Result<()> {
    let mut links = PendingPortableLinks::default();
    links.create(
        portable_path.as_ref(),
        real_path.as_ref(),
        pkg_name,
        extension,
    )?;
    links.keep();
    Ok(())
}

fn portable_directory(portable_path: &Path, pkg_name: &str, extension: &str) -> Result<PathBuf> {
    // `..` in the name would escape the portable root.
    if !is_safe_component(pkg_name) {
        return Err(PackageError::Custom(format!(
            "refusing to create portable link with unsafe package name: {pkg_name}"
        )));
    }
    let base_dir = env::current_dir().with_context(|| "retrieving current directory".into())?;
    let portable_path = if portable_path.is_absolute() {
        portable_path
    } else {
        &base_dir.join(portable_path)
    };
    let portable_path = portable_path.join(pkg_name).with_extension(extension);

    fs::create_dir_all(&portable_path)
        .with_context(|| format!("creating directory {}", portable_path.display()))?;
    Ok(portable_path)
}

/// Sets up portable directories for a package.
///
/// Creates symlinks for home, config, share, and cache directories based
/// on the provided portable path options.
///
/// # Arguments
///
/// * `bin_path` - Path to the package binary
/// * `package` - Package metadata
/// * `portable` - Base portable path (overrides all individual paths)
/// * `portable_home` - Path for home directory
/// * `portable_config` - Path for config directory
/// * `portable_share` - Path for share directory
/// * `portable_cache` - Path for cache directory
///
/// # Errors
///
/// Returns [`PackageError`] if `package.pkg_name()` is not a single safe
/// path component, or if directory creation or symlink fails.
pub fn setup_portable_dir<P: AsRef<Path>, T: PackageExt>(
    bin_path: P,
    package: &T,
    portable: Option<&str>,
    portable_home: Option<&str>,
    portable_config: Option<&str>,
    portable_share: Option<&str>,
    portable_cache: Option<&str>,
) -> Result<()> {
    let mut links = PendingPortableLinks::default();
    setup_portable_dir_with_config(
        bin_path,
        package,
        portable,
        portable_home,
        portable_config,
        portable_share,
        portable_cache,
        &get_config(),
        &mut links,
    )?;
    links.keep();
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn setup_portable_dir_with_config<P: AsRef<Path>, T: PackageExt>(
    bin_path: P,
    package: &T,
    portable: Option<&str>,
    portable_home: Option<&str>,
    portable_config: Option<&str>,
    portable_share: Option<&str>,
    portable_cache: Option<&str>,
    config: &soar_config::config::Config,
    links: &mut PendingPortableLinks,
) -> Result<()> {
    // The package name lands in the portable directory name, so it must be
    // a single path component.
    if !is_safe_component(package.pkg_name()) {
        return Err(PackageError::Custom(format!(
            "refusing to set up portable directories with unsafe package name: {}",
            package.pkg_name()
        )));
    }
    // Packages that carry an id keep their existing directory name. Without
    // one the family has to stand in, or two packages sharing a name would
    // share a portable directory. Neither is trusted to be a single path
    // component: both come from metadata, and one holding `..` would put the
    // directory outside the portable root. The root can name an unset
    // variable, so it is resolved only for an option that uses it.
    let portable_dir_base = || -> Result<PathBuf> {
        Ok(config.get_portable_dirs()?.join(portable_dir_name(
            package.pkg_name(),
            package.pkg_id(),
            package.pkg_family(),
        )))
    };
    let bin_path = bin_path.as_ref();

    let pkg_name = package.pkg_name();
    let pkg_config = bin_path.with_extension("config");
    let pkg_home = bin_path.with_extension("home");
    let pkg_share = bin_path.with_extension("share");
    let pkg_cache = bin_path.with_extension("cache");

    let (portable_home, portable_config, portable_share, portable_cache) =
        if let Some(portable) = portable {
            (
                Some(portable),
                Some(portable),
                Some(portable),
                Some(portable),
            )
        } else {
            (
                portable_home,
                portable_config,
                portable_share,
                portable_cache,
            )
        };

    for (opt, target, kind) in [
        (portable_home, &pkg_home, "home"),
        (portable_config, &pkg_config, "config"),
        (portable_share, &pkg_share, "share"),
        (portable_cache, &pkg_cache, "cache"),
    ] {
        if let Some(val) = opt {
            let base = if val.is_empty() {
                portable_dir_base()?
            } else {
                PathBuf::from(val)
            };
            links.create(&base, target, pkg_name, kind)?;
        }
    }

    Ok(())
}

/// Integrates a package with the desktop environment.
///
/// This function handles format-specific integration including:
/// - Desktop file symlinking
/// - Icon symlinking with dimension normalization
/// - AppImage resource extraction
/// - Portable directory setup
///
/// # Arguments
///
/// * `install_dir` - Directory where the package is installed
/// * `package` - Package metadata
/// * `bin_path` - Optional path to the actual binary (if None, uses install_dir/pkg_name)
/// * `portable` - Base portable path
/// * `portable_home` - Path for home directory
/// * `portable_config` - Path for config directory
/// * `portable_share` - Path for share directory
/// * `portable_cache` - Path for cache directory
/// * `desktop` - Whether to link desktop entries and icons. Without it, only
///   the portable directories are set up
///
/// # Errors
///
/// Returns [`PackageError`] if the package name is not a single safe path
/// component, or if integration fails.
#[allow(clippy::too_many_arguments)]
pub async fn integrate_package<P: AsRef<Path>, T: PackageExt>(
    install_dir: P,
    package: &T,
    bin_path: Option<&Path>,
    portable: Option<&str>,
    portable_home: Option<&str>,
    portable_config: Option<&str>,
    portable_share: Option<&str>,
    portable_cache: Option<&str>,
    desktop: bool,
    config: &soar_config::config::Config,
) -> Result<()> {
    integrate_pending_package(
        install_dir,
        package,
        bin_path,
        portable,
        portable_home,
        portable_config,
        portable_share,
        portable_cache,
        desktop,
        config,
    )
    .await?
    .keep();
    Ok(())
}

/// Refreshes the icon theme when dropped, if an icon was linked, so an error
/// after the link does not leave the theme stale. It keeps the mtime of the
/// theme from before any link, which creating a size directory resets.
struct IconThemeRefresh {
    theme_dir: PathBuf,
    before: Option<SystemTime>,
    linked_icon: bool,
}

impl Drop for IconThemeRefresh {
    fn drop(&mut self) {
        if self.linked_icon {
            refresh_icon_theme(&self.theme_dir, self.before);
        }
    }
}

/// Like [`integrate_package`], but keep the portable links reversible until
/// the caller records the install. An incomplete install can be retried in
/// the same directory with a different set of portable paths.
///
/// Without `desktop`, only the portable directories are set up: the package
/// gets no desktop entries or icons.
///
/// # Errors
///
/// Returns [`PackageError`] if integration fails.
#[allow(clippy::too_many_arguments)]
pub async fn integrate_pending_package<P: AsRef<Path>, T: PackageExt>(
    install_dir: P,
    package: &T,
    bin_path: Option<&Path>,
    portable: Option<&str>,
    portable_home: Option<&str>,
    portable_config: Option<&str>,
    portable_share: Option<&str>,
    portable_cache: Option<&str>,
    desktop: bool,
    config: &soar_config::config::Config,
) -> Result<PendingPortableLinks> {
    let install_dir = install_dir.as_ref();
    let pkg_name = package.pkg_name();
    // The name is joined onto the install dir and interpolated into
    // portable paths below.
    if !is_safe_component(pkg_name) {
        return Err(PackageError::Custom(format!(
            "refusing to integrate package with unsafe name: {pkg_name}"
        )));
    }
    debug!(pkg_name = pkg_name, install_dir = %install_dir.display(), "integrating package with desktop environment");
    let bin_path = bin_path
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| install_dir.join(pkg_name));

    let system_mode = config.is_system();

    let mut reader = BufReader::new(
        File::open(&bin_path).with_context(|| format!("opening {}", bin_path.display()))?,
    );
    let file_type = get_file_type(&mut reader)?;
    // An AppImage or onelf entry in the directory is one soar wrote, under a
    // name that is not the upstream one.
    let names_upstream = !matches!(file_type, PackageFormat::AppImage | PackageFormat::Onelf);

    let mut icon_paths: Vec<PathBuf> = Vec::new();
    let mut desktop_paths: Vec<PathBuf> = Vec::new();
    let mut collect_action = |path: &Path| -> Result<()> {
        // Never treat the package binary itself as a desktop file. Its name can
        // legitimately end in `.desktop`, but its contents are the executable.
        if path == bin_path.as_path() {
            return Ok(());
        }
        // Shipped links stay in place, untouched; anything not provably a
        // regular file is skipped the same way.
        if !fs::symlink_metadata(path).is_ok_and(|m| m.is_file()) {
            debug!(path = %path.display(), "skipping package entry that is not a regular file");
            return Ok(());
        }
        let ext = path.extension();
        if ext == Some(OsStr::new("png")) || ext == Some(OsStr::new("svg")) {
            icon_paths.push(path.to_path_buf());
        } else if ext == Some(OsStr::new("desktop")) {
            desktop_paths.push(path.to_path_buf());
        }
        Ok(())
    };
    if desktop {
        walk_dir(install_dir, &mut collect_action)?;
    }

    let theme_dir = config.get_icons_path();
    let mut refresh = IconThemeRefresh {
        before: fs::metadata(&theme_dir).and_then(|m| m.modified()).ok(),
        theme_dir,
        linked_icon: false,
    };
    let mut icon_stems: HashSet<String> = HashSet::new();
    for path in &icon_paths {
        if link_icon(
            install_dir,
            path,
            pkg_name,
            system_mode,
            &mut refresh.linked_icon,
        )?
        .is_some()
        {
            icon_stems.insert(
                path.file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
            );
        }
    }

    for path in &desktop_paths {
        // Only rewrite the Icon field when this desktop file has a matching
        // icon shipped by the package (matched by file stem).
        let icon_name = path
            .file_stem()
            .map(|stem| stem.to_string_lossy())
            .filter(|stem| icon_stems.contains(&**stem))
            .map(|stem| managed_icon_name(pkg_name, &stem));
        let wm_class = path
            .file_stem()
            .filter(|_| names_upstream)
            .map(|stem| stem.to_string_lossy());
        symlink_desktop_with_config(
            install_dir,
            path,
            package,
            icon_name.as_deref(),
            wm_class.as_deref(),
            config,
        )?;
    }

    let has_icon = !icon_paths.is_empty();
    let has_desktop = !desktop_paths.is_empty();
    // The formats below extract their desktop file as `{pkg_name}.desktop`, so
    // only an icon under that stem can be the one it refers to.
    let pkg_icon_name = icon_stems.contains(pkg_name).then_some(pkg_name);

    let mut links = PendingPortableLinks::default();
    trace!(file_type = ?file_type, "detected package format");
    match file_type {
        PackageFormat::AppImage | PackageFormat::RunImage => {
            if desktop && matches!(file_type, PackageFormat::AppImage) {
                trace!("integrating AppImage resources");
                if let Err(err) = integrate_appimage(
                    install_dir,
                    &bin_path,
                    package,
                    has_icon,
                    pkg_icon_name,
                    has_desktop,
                    config,
                    &mut refresh.linked_icon,
                )
                .await
                {
                    warn!(error = %err, "could not set up desktop integration for {pkg_name}");
                }
            }
            trace!("setting up portable directories");
            setup_portable_dir_with_config(
                bin_path,
                package,
                portable,
                portable_home,
                portable_config,
                portable_share,
                portable_cache,
                config,
                &mut links,
            )?;
        }
        PackageFormat::FlatImage => {
            trace!("setting up FlatImage portable config");
            let parent = bin_path.parent().ok_or_else(|| {
                PackageError::Custom(format!(
                    "cannot determine parent directory for path: {}",
                    bin_path.display()
                ))
            })?;
            setup_portable_dir_with_config(
                format!("{}/.{}", parent.display(), pkg_name),
                package,
                None,
                None,
                portable_config,
                None,
                None,
                config,
                &mut links,
            )?;
        }
        PackageFormat::Onelf if desktop => {
            trace!("integrating onelf resources");
            if let Err(err) = integrate_onelf(
                install_dir,
                &bin_path,
                package,
                has_icon,
                pkg_icon_name,
                has_desktop,
                config,
                &mut refresh.linked_icon,
            )
            .await
            {
                warn!(error = %err, "could not set up desktop integration for {pkg_name}");
            }
        }
        PackageFormat::Wrappe => {
            trace!("setting up Wrappe portable directory");
            stage_wrappe_portable_dir(&bin_path, pkg_name, portable, &mut links)?;
        }
        _ => {}
    }

    debug!(
        pkg_name = pkg_name,
        has_desktop = has_desktop,
        has_icon = has_icon,
        "package integration completed"
    );
    Ok(links)
}

/// The name of the default portable directory of a package.
///
/// A name longer than a file name can be becomes its hash. A family from a
/// long URL can make it that long.
fn portable_dir_name(pkg_name: &str, pkg_id: Option<&str>, family: Option<&str>) -> String {
    let family = family.filter(|f| is_safe_component(f));
    let name = match (pkg_id.filter(|id| is_safe_component(id)), family) {
        (Some(pkg_id), _) => format!("{pkg_name}-{pkg_id}"),
        (None, Some(family)) => format!("{pkg_name}-{family}"),
        (None, None) => pkg_name.to_string(),
    };
    if name.len() > 255 {
        soar_utils::hash::hash_string(&name)
    } else {
        name
    }
}

#[cfg(test)]
#[path = "common_tests.rs"]
mod tests;
