use std::{
    collections::HashSet,
    env,
    ffi::OsString,
    io::{self, Write},
    path::Path,
    process::Command,
};

use clap::CommandFactory as _;
use nu_ansi_term::Color::{Blue, Cyan, Green, Magenta, Red, Yellow};
use soar_config::{
    config::is_system_mode,
    packages::{PackagesConfig, is_stav},
};
use soar_core::{SoarResult, error::SoarError};
use soar_operations::{ApplyDiff, ApplyReport, SoarContext, apply};
use tabled::{
    builder::Builder,
    settings::{Panel, Style, themes::BorderCorrection},
};
use tracing::{error, info, warn};

use crate::{
    cli::Args,
    json_output::{self, ApplyDiffJson},
    progress::create_wait_job,
    utils::{Colored, Icons, display_settings, icon_or, json_enabled, progress_enabled},
};

/// The arguments `args` without `-c`/`--config`: the system pass reads the
/// machine's settings, whichever file the user's own settings come from.
///
/// Short options are read as clap reads them, so `-vcfile` keeps `-v`, while
/// `-Pc` is `-P` with the value `c`.
fn without_config(args: impl Iterator<Item = OsString>) -> Vec<OsString> {
    let command = Args::command();
    let apply = command.find_subcommand("apply");
    let takes_value = |short: char| {
        command
            .get_arguments()
            .chain(apply.into_iter().flat_map(|apply| apply.get_arguments()))
            .any(|arg| arg.get_short() == Some(short) && arg.get_action().takes_values())
    };
    let mut kept = Vec::new();
    let mut args = args.peekable();
    while let Some(arg) = args.next() {
        let text = arg.to_string_lossy().into_owned();
        if text == "--" {
            kept.push(arg);
            kept.extend(args);
            break;
        }
        if text == "--config" {
            args.next();
            continue;
        }
        if text.starts_with("--config=") {
            continue;
        }
        let Some(shorts) = text
            .strip_prefix('-')
            .filter(|s| !s.is_empty() && !s.starts_with('-'))
        else {
            kept.push(arg);
            continue;
        };
        let mut cluster = String::new();
        for (at, short) in shorts.char_indices() {
            if short == 'c' {
                if at + 1 == shorts.len() {
                    args.next();
                }
                break;
            }
            cluster.push(short);
            if takes_value(short) {
                cluster.push_str(&shorts[at + short.len_utf8()..]);
                break;
            }
        }
        if cluster.len() == shorts.len() {
            kept.push(arg);
        } else if !cluster.is_empty() {
            kept.push(format!("-{cluster}").into());
        }
    }
    kept
}

/// Hands the packages marked `system = true` to a privileged pass over the same
/// file.
///
/// soar installs into one tree per process: the root, the symlink directories
/// and the database all follow the mode it started in. So the system-wide
/// packages are applied by a second `soar --system apply` over the same file,
/// which escalates itself. Running the whole thing as root instead would leave
/// root-owned files throughout the user's tree.
fn apply_system_packages(count: usize, packages_path: Option<&Path>) -> SoarResult<()> {
    info!(
        "\n{} system package(s) declared, applying to the system tree",
        Colored(Blue, count)
    );

    let exe = env::current_exe()
        .map_err(|err| SoarError::Custom(format!("finding the soar executable: {err}")))?;

    // Forwarding the command as given, rather than rebuilding it flag by flag,
    // is what carries every global option through to the system pass.
    let mut cmd = Command::new(exe);
    cmd.arg("--system")
        .args(without_config(env::args_os().skip(1)))
        .arg("--only-system");

    // `--packages` rejects a second occurrence, so it is named only when the
    // command being forwarded did not name it already.
    if let Some(packages_path) = packages_path {
        cmd.arg("--packages").arg(packages_path);
    }

    let status = cmd
        .status()
        .map_err(|err| SoarError::Custom(format!("running the system-wide apply: {err}")))?;

    if !status.success() {
        return Err(SoarError::Custom(
            "system-wide apply failed; the user packages above were applied".into(),
        ));
    }

    Ok(())
}

pub async fn apply_packages(
    ctx: &SoarContext,
    prune: bool,
    dry_run: bool,
    yes: bool,
    packages_config: Option<String>,
    no_verify: bool,
    only_system: bool,
) -> SoarResult<()> {
    if only_system && !is_system_mode() {
        return Err(SoarError::Custom(
            "--only-system selects from the system tree and needs --system".into(),
        ));
    }

    let packages_path = PackagesConfig::resolve_path(packages_config.as_deref())?;
    let config = PackagesConfig::load_from(&packages_path)?;

    // A user's file reaches system mode only through the privileged pass, which
    // was sent for its marked packages and has no business with the rest.
    let (resolved, deferred_system): (Vec<_>, Vec<_>) = if is_system_mode() {
        let mut declared = config.resolved_packages();
        if only_system {
            declared.retain(|pkg| pkg.system);
        }
        (declared, Vec::new())
    } else {
        config
            .resolved_packages()
            .into_iter()
            .partition(|pkg| !pkg.system)
    };

    // A dry run with --json is a question: it answers with the diff. With
    // nothing declared, apply changes nothing, so the diff is empty.
    let answers_with_diff = dry_run && json_enabled();
    if answers_with_diff && resolved.is_empty() && deferred_system.is_empty() {
        json_output::emit(&ApplyDiffJson::new(&ApplyDiff::default()))?;
        return Ok(());
    }

    let apply_system = |count: usize| {
        apply_system_packages(count, packages_config.is_none().then_some(&*packages_path))
    };

    if resolved.is_empty() && !answers_with_diff {
        if !dry_run {
            apply::record_lock(&[], &[], &packages_path.to_string_lossy());
        }
        if deferred_system.is_empty() {
            info!("No packages declared in configuration");
            return Ok(());
        }
        return apply_system(deferred_system.len());
    }

    info!("Loaded {} package declaration(s)", resolved.len());

    // Declarations backed by a remote source are resolved over the network here.
    let spinner = create_wait_job(&format!(
        "resolving {} package declaration(s)",
        resolved.len()
    ));
    let resolution = apply::compute_diff_for_file(ctx, &resolved, prune, &packages_path).await;
    spinner.finish_and_clear();
    let mut diff = resolution?;
    // A stav file is never rewritten: what is installed goes to its lock.
    if is_stav(&packages_path) {
        diff.pending_version_updates.clear();
    }

    // A user's file is not the whole truth about the system tree. Removing what
    // the machine's own file declares is not that user's call.
    if only_system
        && prune
        && let Some(machine_file) = soar_config::entry::machine_packages_file()?
    {
        let machine = PackagesConfig::load(Some(&machine_file.to_string_lossy()))?;
        let declared: HashSet<String> = machine
            .resolved_packages()
            .into_iter()
            .map(|pkg| pkg.name)
            .collect();
        diff.to_remove
            .retain(|pkg| !declared.contains(&pkg.pkg_name));
    }

    if answers_with_diff {
        json_output::emit(&ApplyDiffJson::new(&diff))?;
        if !deferred_system.is_empty() {
            return apply_system(deferred_system.len());
        }
        return Ok(());
    }

    display_diff(&diff, prune);

    if !diff.has_changes() && !diff.has_toml_updates() {
        if !dry_run {
            apply::record_lock(&diff.to_lock, &diff.read, &packages_path.to_string_lossy());
        }
        if diff.not_found.is_empty() {
            info!("\nAll packages are in sync!");
        }
        let system = if deferred_system.is_empty() {
            Ok(())
        } else {
            apply_system(deferred_system.len())
        };
        if !dry_run {
            check_applied(diff.not_found.len(), 0)?;
        }
        return system;
    }

    if dry_run {
        if diff.has_toml_updates() {
            info!("\nWould update packages.toml:");
            for (pkg_name, version) in &diff.pending_version_updates {
                info!(
                    "  {} {} -> {}",
                    Colored(Blue, pkg_name),
                    Colored(Yellow, "version"),
                    Colored(Green, version)
                );
            }
        }
        info!("\n{} Dry run - no changes made", icon_or("", "[DRY RUN]"));
        if !deferred_system.is_empty() {
            return apply_system(deferred_system.len());
        }
        return Ok(());
    }

    if !yes {
        print!("\nProceed? [y/N] ");
        io::stdout().flush().ok();
        let mut input = String::new();
        io::stdin().read_line(&mut input).ok();
        if !input.trim().eq_ignore_ascii_case("y") {
            info!("Aborted");
            return Ok(());
        }
    }

    let not_found = diff.not_found.len();
    let report =
        apply::execute_apply(ctx, diff, no_verify, &packages_path.to_string_lossy()).await?;
    display_apply_report(&report);

    let system = if deferred_system.is_empty() {
        Ok(())
    } else {
        apply_system(deferred_system.len())
    };
    check_applied(not_found, report.failed.len())?;
    system
}

/// Fails when a declared package was not found or did not install, so that
/// scripts and CI see an apply that left the system short of its declaration.
/// The system pass still runs first, since its packages do not depend on these.
fn check_applied(not_found: usize, failed: usize) -> SoarResult<()> {
    let problems: Vec<String> = [(failed, "failed to apply"), (not_found, "not found")]
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, what)| format!("{count} {what}"))
        .collect();
    if problems.is_empty() {
        return Ok(());
    }
    Err(SoarError::Custom(format!(
        "declared packages were not applied: {}",
        problems.join(", ")
    )))
}

fn display_diff(diff: &ApplyDiff, prune: bool) {
    let settings = display_settings();
    let use_icons = settings.icons();

    if !diff.to_install.is_empty()
        || !diff.to_update.is_empty()
        || (prune && !diff.to_remove.is_empty())
    {
        let mut builder = Builder::new();
        builder.push_record(["", "Package", "Version", "Repository"]);

        for (_resolved, target) in &diff.to_install {
            let pkg = &target.package;
            builder.push_record([
                format!("{}", Colored(Green, icon_or("+", "+"))),
                format!("{}", Colored(Blue, &pkg.pkg_name),),
                format!("{}", Colored(Green, &pkg.version)),
                format!("{}", Colored(Magenta, &pkg.repo_name)),
            ]);
        }

        for (_resolved, target) in &diff.to_update {
            let pkg = &target.package;
            let old_version = target
                .existing_install
                .as_ref()
                .map_or("?".to_string(), |e| e.version.clone());
            builder.push_record([
                format!("{}", Colored(Yellow, icon_or("~", "~"))),
                format!("{}", Colored(Blue, &pkg.pkg_name),),
                format!(
                    "{} -> {}",
                    Colored(Red, &old_version),
                    Colored(Green, &pkg.version)
                ),
                format!("{}", Colored(Magenta, &pkg.repo_name)),
            ]);
        }

        if prune {
            for pkg in &diff.to_remove {
                builder.push_record([
                    format!("{}", Colored(Red, icon_or("-", "-"))),
                    format!("{}", Colored(Blue, &pkg.pkg_name),),
                    format!("{}", Colored(Yellow, &pkg.version)),
                    format!("{}", Colored(Magenta, &pkg.repo_name)),
                ]);
            }
        }

        let table = builder
            .build()
            .with(Panel::header("Package Changes"))
            .with(Style::rounded())
            .with(BorderCorrection {})
            .to_string();

        info!("\n{table}");
    }

    if !diff.not_found.is_empty() {
        info!("\n{} Packages not found:", icon_or(Icons::WARNING, "!"));
        for name in &diff.not_found {
            warn!("  {} {}", icon_or("?", "?"), Colored(Yellow, name));
        }
    }

    let mut summary_builder = Builder::new();

    if !diff.to_install.is_empty() {
        summary_builder.push_record([
            format!("{} To Install", icon_or("+", "+")),
            format!("{}", Colored(Green, diff.to_install.len())),
        ]);
    }
    if !diff.to_update.is_empty() {
        summary_builder.push_record([
            format!("{} To Update", icon_or("~", "~")),
            format!("{}", Colored(Yellow, diff.to_update.len())),
        ]);
    }
    if prune && !diff.to_remove.is_empty() {
        summary_builder.push_record([
            format!("{} To Remove", icon_or("-", "-")),
            format!("{}", Colored(Red, diff.to_remove.len())),
        ]);
    }
    if !diff.in_sync.is_empty() {
        summary_builder.push_record([
            format!("{} In Sync", icon_or(Icons::CHECK, "*")),
            format!("{}", Colored(Cyan, diff.in_sync.len())),
        ]);
    }
    if !diff.not_found.is_empty() {
        summary_builder.push_record([
            format!("{} Not Found", icon_or(Icons::WARNING, "?")),
            format!("{}", Colored(Yellow, diff.not_found.len())),
        ]);
    }

    if use_icons {
        let summary_table = summary_builder
            .build()
            .with(Panel::header("Summary"))
            .with(Style::rounded())
            .with(BorderCorrection {})
            .to_string();

        info!("\n{summary_table}");
    } else {
        let total_changes = diff.to_install.len() + diff.to_update.len() + diff.to_remove.len();
        if total_changes > 0 || !diff.in_sync.is_empty() {
            info!(
                "\nSummary: {} to install, {} to update, {} to remove, {} in sync",
                diff.to_install.len(),
                diff.to_update.len(),
                if prune { diff.to_remove.len() } else { 0 },
                diff.in_sync.len()
            );
        }
    }
}

fn display_apply_report(report: &ApplyReport) {
    info!("\n{} Apply Summary", icon_or(Icons::CHECK, "*"));
    info!("  Installed: {}", report.installed_count);
    info!("  Updated:   {}", report.updated_count);
    info!("  Removed:   {}", report.removed_count);
    if !report.failed.is_empty() {
        warn!("  Failed:    {}", report.failed.len());
    }
    // The progress display reports each failure as it happens. Without it,
    // the summary is the only place the reason appears.
    if !progress_enabled() {
        for failure in &report.failed {
            error!("Failed to apply {}: {}", failure.pkg_name, failure.error);
        }
    }
}

#[cfg(test)]
#[path = "apply_tests.rs"]
mod tests;
