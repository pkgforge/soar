//! Wrappe format handling.

use std::path::Path;

use super::common::PendingPortableLinks;
use crate::error::{PackageError, Result};

/// Sets up portable directory for a Wrappe package.
///
/// Wrappe packages use a special `.wrappe` extension for their portable
/// data directories.
///
/// # Arguments
///
/// * `bin_path` - Path to the binary
/// * `pkg_name` - Package name
/// * `portable` - Optional portable directory path
///
/// # Errors
///
/// Returns [`PackageError`] if directory creation or symlink fails.
pub fn setup_wrappe_portable_dir<P: AsRef<Path>>(
    bin_path: P,
    pkg_name: &str,
    portable: Option<&str>,
) -> Result<()> {
    let mut links = PendingPortableLinks::default();
    stage_wrappe_portable_dir(bin_path.as_ref(), pkg_name, portable, &mut links)?;
    links.keep();
    Ok(())
}

pub(super) fn stage_wrappe_portable_dir(
    bin_path: &Path,
    pkg_name: &str,
    portable: Option<&str>,
    links: &mut PendingPortableLinks,
) -> Result<()> {
    let package_path = bin_path.parent().ok_or_else(|| {
        PackageError::Custom(format!(
            "cannot determine parent directory for path: {}",
            bin_path.display()
        ))
    })?;
    let real_path = package_path.join(format!(".{pkg_name}.wrappe"));

    if let Some(portable) = portable
        && !portable.is_empty()
    {
        links.create(Path::new(portable), &real_path, pkg_name, "wrappe")?;
    }

    Ok(())
}
