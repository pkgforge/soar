use nu_ansi_term::Color::{Blue, Cyan, Magenta, Red};
use soar_core::{SoarResult, error::SoarError};
use soar_operations::{SoarContext, switch};
use soar_utils::bytes::format_bytes;
use tracing::info;

use crate::utils::{Colored, get_valid_selection};

pub async fn use_alternate_package(ctx: &SoarContext, name: &str) -> SoarResult<()> {
    let variants = switch::list_variants(ctx, name)?;

    if variants.is_empty() {
        return Err(SoarError::Custom(format!(
            "package {name} is not installed"
        )));
    }

    for (idx, variant) in variants.iter().enumerate() {
        let package = &variant.package;
        info!(
            active = variant.is_active,
            pkg_name = package.pkg_name,
            pkg_family = package.pkg_family,
            repo_name = package.repo_name,
            pkg_type = package.pkg_type,
            version = package.version,
            size = package.size,
            "[{}] {}{}:{} ({}-{}) ({}){}",
            idx + 1,
            // Two projects can publish the same name, so the family is what
            // tells their variants apart when there is one.
            package
                .pkg_family
                .as_ref()
                .map(|f| format!("{}/", Colored(Magenta, f)))
                .unwrap_or_default(),
            Colored(Blue, &package.pkg_name),
            Colored(Cyan, &package.repo_name),
            package
                .pkg_type
                .as_ref()
                .map(|pkg_type| format!("{}", Colored(Magenta, &pkg_type)))
                .unwrap_or_default(),
            Colored(Magenta, &package.version),
            Colored(Magenta, format_bytes(package.size, 2)),
            if variant.is_active {
                format!(" {}", Colored(Red, "*"))
            } else {
                String::new()
            }
        );
    }

    // A sole variant can still be unlinked, and switching to it links it again.
    let selection = match variants.as_slice() {
        [only] if only.is_active => return Ok(()),
        [_] => 0,
        _ => get_valid_selection(variants.len())?,
    };
    switch::switch_variant(ctx, variants[selection].package.id).await?;

    info!("Switched to {}", variants[selection].package.pkg_name);

    Ok(())
}
