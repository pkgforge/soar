use std::{path::Path, process::Command};

use soar_config::{
    config::{Config, get_config, resolve_sandbox_path},
    packages::SandboxConfig,
};
use tracing::{debug, warn};

use crate::{SoarError, SoarResult, error::ErrorContext, sandbox};

/// Environment variables passed to hook commands.
pub struct HookEnv<'a> {
    pub install_dir: &'a Path,
    pub pkg_name: &'a str,
    pub pkg_id: &'a str,
    pub pkg_version: &'a str,
}

/// Resolve the merged defaults and package paths only for the pass running
/// the hook or build, after a recipe has been evaluated at its version.
pub(super) fn resolved_sandbox(
    settings: Option<&SandboxConfig>,
    system_mode: bool,
) -> SoarResult<sandbox::SandboxConfig> {
    let mut config = sandbox::SandboxConfig::new();
    let Some(settings) = settings else {
        return Ok(config);
    };

    let resolve = |field: &str, path: &str| {
        resolve_sandbox_path(path, system_mode).map_err(|err| {
            SoarError::SandboxPathRule {
                path: path.to_owned(),
                reason: format!("sandbox.{field}: {err}"),
            }
        })
    };
    config.required = settings.is_required();
    config.network.allow_all = settings.allows_network();
    for path in &settings.fs_read {
        config.fs_read.push(resolve("fs_read", path)?);
    }
    for path in &settings.fs_write {
        config.fs_write.push(resolve("fs_write", path)?);
    }
    Ok(config)
}

pub(super) fn hook_sandbox(
    config: &Config,
    settings: Option<&SandboxConfig>,
) -> SoarResult<Option<sandbox::SandboxConfig>> {
    if settings.is_some_and(|s| !s.is_enabled()) || !sandbox::is_landlock_supported() {
        return Ok(None);
    }
    resolved_sandbox(settings, config.is_system()).map(Some)
}

/// Run a hook command with environment variables set.
///
/// This is the shared hook execution logic used by both package installation
/// and removal operations.
pub fn run_hook(
    hook_name: &str,
    command: &str,
    env: &HookEnv,
    sandbox_config: Option<&SandboxConfig>,
) -> SoarResult<()> {
    run_hook_with_config(&get_config(), hook_name, command, env, sandbox_config)
}

pub(super) fn run_hook_with_config(
    config: &Config,
    hook_name: &str,
    command: &str,
    env: &HookEnv,
    sandbox_config: Option<&SandboxConfig>,
) -> SoarResult<()> {
    debug!("running {} hook: {}", hook_name, command);

    let bin_dir = config.get_bin_path()?;

    let env_vars: Vec<(&str, &str)> = vec![
        ("INSTALL_DIR", env.install_dir.to_str().unwrap_or("")),
        ("BIN_DIR", bin_dir.to_str().unwrap_or("")),
        ("PKG_NAME", env.pkg_name),
        ("PKG_ID", env.pkg_id),
        ("PKG_VERSION", env.pkg_version),
    ];

    let status = if let Some(grants) = hook_sandbox(config, sandbox_config)? {
        debug!("running {} hook with Landlock sandbox", hook_name);
        sandbox::SandboxedCommand::new(command)
            .working_dir(env.install_dir)
            .read_path(&bin_dir)
            .envs(env_vars)
            .config(grants)
            .run()?
    } else {
        let sandbox_enabled = sandbox_config.is_none_or(|s| s.is_enabled());
        if sandbox_enabled && sandbox_config.is_some_and(|s| s.is_required()) {
            return Err(SoarError::Custom(format!(
                "{} hook requires sandbox but Landlock is not available on this system. \
                 Either upgrade to Linux 5.13+ or set sandbox.require = false.",
                hook_name
            )));
        }

        if !sandbox_enabled {
            debug!(
                "sandbox explicitly disabled, running {} hook without sandbox",
                hook_name
            );
        } else {
            warn!(
                "Landlock not supported, running {} hook without sandbox",
                hook_name
            );
        }
        Command::new("sh")
            .arg("-c")
            .arg(command)
            .env("INSTALL_DIR", env.install_dir)
            .env("BIN_DIR", &bin_dir)
            .env("PKG_NAME", env.pkg_name)
            .env("PKG_ID", env.pkg_id)
            .env("PKG_VERSION", env.pkg_version)
            .current_dir(env.install_dir)
            .status()
            .with_context(|| format!("executing {} hook", hook_name))?
    };

    if !status.success() {
        return Err(SoarError::Custom(format!(
            "{} hook failed with exit code: {}",
            hook_name,
            status.code().unwrap_or(-1)
        )));
    }

    Ok(())
}

#[cfg(test)]
#[path = "hooks_tests.rs"]
mod tests;
