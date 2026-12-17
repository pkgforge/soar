use std::{
    env,
    ffi::OsString,
    fs,
    io::{IsTerminal as _, Read, Write as _},
    os::unix::fs::PermissionsExt as _,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex},
};

use apply::apply_packages;
use clap::{CommandFactory, Parser};
use cli::Args;
use download::{DownloadContext, create_regex_patterns, download};
use health::{display_health, remove_broken_packages, remove_broken_symlinks};
use indicatif::ProgressBar;
use install::install_packages;
use json2db::json_to_db;
use list::{list_installed_packages, list_packages, query_package, search_packages};
use logging::setup_logging;
use progress::{ProgressGuard, create_download_job, handle_download_progress, spawn_event_handler};
use remove::remove_packages;
use run::run_package;
use soar_config::{
    config::{
        self, PATH_ENV_SUFFIXES, enable_system_mode, generate_default_config, get_config,
        path_env_var, set_current_profile,
    },
    edit,
    entry::{self, SettingsFile},
};
use soar_core::{
    SoarResult,
    error::{ErrorContext, SoarError},
    utils::{cleanup_cache, setup_required_paths},
};
use soar_dl::http_client::configure_http_client;
use soar_events::EventSinkHandle;
use soar_operations::SoarContext;
use tracing::{debug, info, warn};
use update::update_packages;
use ureq::{
    Proxy,
    config::IpFamily,
    http::{HeaderMap, HeaderName, HeaderValue},
};
use use_package::use_alternate_package;
use utils::{COLOR, progress_enabled};

mod apply;
mod cli;
mod download;
mod health;
mod install;
mod json2db;
mod json_output;
mod list;
mod logging;
mod plugin_manifest;
mod progress;
mod recipe;
mod remove;
mod repo;
mod run;
mod update;
mod url_handler;
#[path = "use.rs"]
mod use_package;
mod utils;

#[cfg(feature = "self")]
mod self_actions;

#[cfg(feature = "self")]
use self_actions::process_self_action;

/// musl's allocator is slow under concurrent workloads, so musl builds swap in
/// mimalloc; glibc builds keep the system allocator.
#[cfg(target_env = "musl")]
#[global_allocator]
static GLOBAL_ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

pub fn create_context() -> (SoarContext, Option<ProgressGuard>) {
    create_context_for(false)
}

/// Build the context, putting the event stream where the command leaves room
/// for it: a command answering with one JSON document keeps stdout for the
/// answer, so its events go to stderr.
pub fn create_context_for(answers_with_document: bool) -> (SoarContext, Option<ProgressGuard>) {
    let config = get_config();

    if utils::json_enabled() {
        let events: EventSinkHandle = if answers_with_document {
            Arc::new(soar_events::JsonLinesSink::stderr())
        } else {
            Arc::new(soar_events::JsonLinesSink::stdout())
        };
        return (SoarContext::new(config, events), None);
    }

    if progress_enabled() {
        let (sink, receiver) = soar_events::ChannelSink::new();
        let events: EventSinkHandle = Arc::new(sink);
        let ctx = SoarContext::new(config, events);
        let guard = spawn_event_handler(receiver);
        (ctx, Some(guard))
    } else {
        let events: EventSinkHandle = Arc::new(soar_events::NullSink);
        let ctx = SoarContext::new(config, events);
        (ctx, None)
    }
}

/// Whether `--json` makes this command answer with a single JSON document.
fn answers_with_document(command: &cli::Commands) -> bool {
    matches!(
        command,
        cli::Commands::ListPackages { .. }
            | cli::Commands::ListInstalledPackages { .. }
            | cli::Commands::Search { .. }
            | cli::Commands::Query { .. }
            | cli::Commands::Env
            | cli::Commands::Update {
                check: true,
                ..
            }
            | cli::Commands::Apply {
                dry_run: true,
                ..
            }
            | cli::Commands::Repo {
                action: cli::RepoAction::List,
            }
    )
}

/// An unused environment override must not prevent a command from running.
/// Stealth skips loading settings. Commands that discover declarations still
/// need the selected file, but an explicit `--packages` names them directly.
fn selects_settings_file(args: &Args, stealth: bool) -> bool {
    if args.config.is_some() {
        return true;
    }
    if matches!(args.command, cli::Commands::Recipe { .. }) {
        return false;
    }
    if let cli::Commands::Clean {
        cache,
        broken_symlinks,
        broken,
    } = args.command
    {
        // With no flags, clean also removes broken packages and reads their hooks.
        return !stealth || broken || (!cache && !broken_symlinks);
    }
    #[cfg(feature = "self")]
    if matches!(args.command, cli::Commands::SelfCmd { .. }) {
        return !stealth;
    }
    !stealth
        || !matches!(
            args.command,
            cli::Commands::Completions { .. }
                | cli::Commands::PluginManifest
                | cli::Commands::Install { .. }
                | cli::Commands::Apply {
                    packages_config: Some(_),
                    ..
                }
                | cli::Commands::Url { .. }
                | cli::Commands::Search { .. }
                | cli::Commands::Query { .. }
                | cli::Commands::ListPackages { .. }
                | cli::Commands::ListInstalledPackages { .. }
                | cli::Commands::Download { .. }
                | cli::Commands::Health
                | cli::Commands::Sync
                | cli::Commands::Run { .. }
                | cli::Commands::Use { .. }
                | cli::Commands::Json2Db { .. }
                | cli::Commands::Repo {
                    action: cli::RepoAction::List,
                }
        )
}

/// Whether this command writes to the system installation, and so needs root in
/// system mode.
///
/// Everything else only reads, and the system tree is readable without it, so
/// those run as the invoking user rather than asking for a password to answer a
/// query.
fn requires_root(command: &cli::Commands) -> bool {
    #[cfg(feature = "self")]
    if matches!(command, cli::Commands::SelfCmd { .. }) {
        return true;
    }

    matches!(
        command,
        cli::Commands::Install { .. }
            | cli::Commands::Remove { .. }
            | cli::Commands::Sync
            | cli::Commands::Run { .. }
            | cli::Commands::Use { .. }
            | cli::Commands::Clean { .. }
            | cli::Commands::Url { .. }
            | cli::Commands::DefConfig { .. }
            | cli::Commands::DefPackages
            | cli::Commands::Update {
                check: false,
                ..
            }
            | cli::Commands::Apply {
                dry_run: false,
                ..
            }
            | cli::Commands::Config {
                edit: Some(_),
                ..
            }
            | cli::Commands::Config {
                action: Some(cli::ConfigAction::Set { .. } | cli::ConfigAction::Unset { .. }),
                ..
            }
            | cli::Commands::Config {
                migrate: true,
                ..
            }
            | cli::Commands::Repo {
                action: cli::RepoAction::Add { .. }
                    | cli::RepoAction::Update { .. }
                    | cli::RepoAction::Remove { .. },
            }
    )
}

/// Directories a privilege escalation tool is taken from.
///
/// They are writable only by root. A tool found through `PATH` could be any
/// program the user's environment points at, which would then show the
/// password prompt.
const ESCALATION_DIRS: &[&str] = &[
    "/run/wrappers/bin",
    "/usr/local/bin",
    "/usr/bin",
    "/bin",
    "/usr/sbin",
    "/sbin",
];

/// The absolute path of `doas` or else `sudo`, from [`ESCALATION_DIRS`].
///
/// Probing by running the escalation tool would prompt for a password just to
/// learn whether it is installed, which is what the caller is trying to avoid.
fn find_escalation_tool() -> Option<PathBuf> {
    ["doas", "sudo"].iter().find_map(|name| {
        ESCALATION_DIRS
            .iter()
            .map(|dir| Path::new(dir).join(name))
            .find(|path| {
                fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            })
    })
}

/// Handle system mode - check for root privileges and re-exec with sudo/doas if needed
fn handle_system_mode(command: &cli::Commands) -> SoarResult<()> {
    if nix::unistd::geteuid().is_root() {
        enable_system_mode();
        return Ok(());
    }

    // A read-only command reads exactly what root would, so escalating buys
    // nothing: point it at the system tree and let it run as the user.
    if !requires_root(command) {
        enable_system_mode();
        return Ok(());
    }

    let current_exe = env::current_exe()
        .map_err(|e| SoarError::Custom(format!("Failed to get current executable path: {e}")))?;
    let args: Vec<String> = env::args().skip(1).collect();

    let escalation_cmd = find_escalation_tool().ok_or_else(|| {
        SoarError::Custom(format!(
            "System mode requires root privileges. Neither 'doas' nor 'sudo' found in {}.",
            ESCALATION_DIRS.join(", ")
        ))
    })?;

    debug!(
        "System mode requires root privileges. Re-executing with {}...",
        escalation_cmd.display()
    );

    // sudo and doas both reset the environment, so the system overrides are
    // handed to the privileged process explicitly. Without this, a read-only
    // `--system` command and a privileged one would resolve different trees.
    let forwarded: Vec<OsString> = PATH_ENV_SUFFIXES
        .iter()
        .filter_map(|suffix| {
            let var = path_env_var(suffix, true);
            env::var_os(&var).map(|value| {
                let mut assignment = OsString::from(format!("{var}="));
                assignment.push(value);
                assignment
            })
        })
        .collect();

    let mut command = Command::new(&escalation_cmd);
    if !forwarded.is_empty() {
        command.arg("env").args(&forwarded);
    }
    command.arg(&current_exe);
    // The reset environment drops `NO_COLOR`, so the decision goes as a flag.
    let has_flag = args
        .iter()
        .take_while(|arg| *arg != "--")
        .any(|arg| arg == "--no-color");
    if !utils::color_enabled() && !has_flag {
        command.arg("--no-color");
    }

    let status = command.args(&args).status().with_context(|| {
        format!(
            "executing {} {:?} {:?}",
            escalation_cmd.display(),
            current_exe,
            args
        )
    })?;

    std::process::exit(status.code().unwrap_or(1));
}

/// Replaces a `-` among `values` with the words `read` supplies.
///
/// This runs on lists clap has already parsed, so whatever stdin holds can
/// only ever be names in that list: a word read there never becomes a flag.
fn splice_stdin(
    values: &mut Vec<String>,
    read: impl FnOnce() -> SoarResult<String>,
) -> SoarResult<()> {
    let Some(pos) = values.iter().position(|value| value == "-") else {
        return Ok(());
    };
    let input = read()?;
    values.retain(|value| value != "-");
    values.splice(pos..pos, input.split_whitespace().map(String::from));
    Ok(())
}

fn read_stdin_words() -> SoarResult<String> {
    let mut stdin = std::io::stdin();
    if stdin.is_terminal() {
        return Err(SoarError::Custom(
            "`-` reads names from stdin, but stdin is a terminal".into(),
        ));
    }
    let mut buffer = String::new();
    stdin
        .read_to_string(&mut buffer)
        .with_context(|| "reading names from stdin".to_string())?;
    Ok(buffer)
}

/// Expands `-` in the package and link lists of `command` from stdin.
fn expand_stdin(command: &mut cli::Commands) -> SoarResult<()> {
    match command {
        cli::Commands::Install {
            packages, ..
        }
        | cli::Commands::Remove {
            packages, ..
        }
        | cli::Commands::Update {
            packages: Some(packages),
            ..
        } => splice_stdin(packages, read_stdin_words),
        cli::Commands::Download {
            links, ..
        } => splice_stdin(links, read_stdin_words),
        _ => Ok(()),
    }
}

/// Parses `--header` values, each `Name: value`.
fn parse_headers(headers: &[String]) -> SoarResult<HeaderMap> {
    headers
        .iter()
        .map(|header| {
            let invalid =
                |reason: &str| SoarError::Custom(format!("invalid --header {header:?}: {reason}"));
            let (name, value) = header
                .split_once(':')
                .ok_or_else(|| invalid("expected `Name: value`"))?;
            let name = HeaderName::from_bytes(name.trim().as_bytes())
                .map_err(|err| invalid(&err.to_string()))?;
            let value =
                HeaderValue::from_str(value.trim()).map_err(|err| invalid(&err.to_string()))?;
            Ok((name, value))
        })
        .collect()
}

/// Reads or changes one setting in the stav program.
fn handle_config_action(action: cli::ConfigAction) -> SoarResult<()> {
    let entry = edit::settings_entry()?.ok_or_else(|| {
        SoarError::Custom(
            "settings come from config.toml, which soar does not edit; run `soar config \
             --migrate` first"
                .to_owned(),
        )
    })?;
    let key = match &action {
        cli::ConfigAction::Get {
            key,
        }
        | cli::ConfigAction::Set {
            key, ..
        }
        | cli::ConfigAction::Unset {
            key,
        } => key.clone(),
    };
    let path = edit::parse_path(&key)?;
    if !matches!(action, cli::ConfigAction::Get { .. })
        && !["settings", "profile", "repository"].contains(&path[0].as_str())
    {
        return Err(SoarError::Custom(format!(
            "`{key}` is not a setting; settings start with `settings`, `profile` or `repository`"
        )));
    }
    match action {
        cli::ConfigAction::Get {
            ..
        } => {
            let value = edit::get(&entry, &path)?;
            if utils::json_enabled() {
                json_output::emit(&serde_json::json!({ "key": key, "value": value }))?;
            } else {
                match value {
                    serde_json::Value::String(text) => info!("{text}"),
                    other => info!("{other}"),
                }
            }
        }
        cli::ConfigAction::Set {
            value, ..
        } => {
            edit::set_text(&entry, &path, &value)?;
            info!("Set {key} in {}", entry.display());
        }
        cli::ConfigAction::Unset {
            ..
        } => {
            edit::apply(&entry, &[edit::Change::Unset(path)])?;
            info!("Unset {key} in {}", entry.display());
        }
    }
    Ok(())
}

/// Prints, opens or migrates the file soar reads its settings from.
///
/// It runs before the configuration loads, so a file that does not load can
/// still be opened and fixed.
fn handle_config(edit: Option<Option<String>>, migrate: bool) -> SoarResult<()> {
    if migrate {
        let migration = soar_config::migrate::migrate(|config, declared| {
            soar_operations::apply::installed_local_locks(config, declared)
                .map_err(|err| soar_config::error::ConfigError::Custom(err.to_string()))
        })?;
        for (from, backup) in &migration.moved {
            info!(
                "Moved {} into {}, and kept it as {}",
                from.display(),
                migration.entry.display(),
                backup.display()
            );
        }
        for note in &migration.notes {
            warn!("{note}");
        }
        return Ok(());
    }

    let file = entry::settings_file();
    if let Some(editor) = edit {
        let editor = editor
            .or_else(|| env::var("EDITOR").ok())
            .unwrap_or_else(|| "vi".to_string());
        let path = file.map_or_else(|_| entry::path(), |file| file.path().to_path_buf());
        return open_in_editor(&editor, &path);
    }
    match file? {
        SettingsFile::Default(path) => {
            warn!(
                "{} does not exist, so every setting has its default. `soar defconfig` writes \
                 one that documents them",
                path.display()
            );
        }
        SettingsFile::Stav(path) | SettingsFile::Toml(path) => {
            let content = fs::read_to_string(&path).map_err(|err| {
                SoarError::IoError {
                    action: format!("reading {}", path.display()),
                    source: err,
                }
            })?;
            info!("{content}");
        }
    }
    Ok(())
}

/// Opens `path` in `editor`, which, like `$EDITOR`, may carry arguments of its
/// own such as `code --wait`. It is run through the shell, with the path
/// passed as an argument rather than spliced into the command line.
fn open_in_editor(editor: &str, path: &Path) -> SoarResult<()> {
    let status = Command::new("sh")
        .arg("-c")
        .arg(format!("{editor} \"$1\""))
        .arg("sh")
        .arg(path)
        .status()
        .with_context(|| format!("executing command {} {}", editor, path.display()))?;
    if !status.success() {
        return Err(SoarError::Custom(format!(
            "{editor} exited with {status} while editing {}",
            path.display()
        )));
    }
    Ok(())
}

async fn handle_cli() -> SoarResult<()> {
    let mut args = Args::parse();

    let terminals = std::io::stdout().is_terminal() && std::io::stderr().is_terminal();
    if args.no_color || !utils::wants_color(std::env::var_os("NO_COLOR").as_deref(), terminals) {
        *COLOR.write().unwrap() = false;
        console::set_colors_enabled(false);
        console::set_colors_enabled_stderr(false);
    }

    expand_stdin(&mut args.command)?;

    setup_logging(&args);

    if args.no_progress {
        let mut progress = utils::PROGRESS.write().unwrap();
        *progress = false;
    }

    if args.json {
        *utils::JSON.write().unwrap() = true;
        // The progress display writes to the same stream as the events.
        *utils::PROGRESS.write().unwrap() = false;
    }

    if args.system {
        handle_system_mode(&args.command)?;
    }

    if selects_settings_file(&args, env::var("SOAR_STEALTH").is_ok()) {
        entry::select_settings_file(args.config.as_deref())?;
    }

    let proxy = args
        .proxy
        .as_deref()
        .map(|proxy| {
            Proxy::new(proxy)
                .map_err(|err| SoarError::Custom(format!("invalid --proxy {proxy:?}: {err}")))
        })
        .transpose()?;
    let headers = args.header.as_deref().map(parse_headers).transpose()?;
    let user_agent = args.user_agent.clone();
    let ip_family = match (args.ipv4, args.ipv6) {
        (true, _) => Some(IpFamily::Ipv4Only),
        (_, true) => Some(IpFamily::Ipv6Only),
        _ => None,
    };

    configure_http_client(|config| {
        if proxy.is_some() {
            config.proxy = proxy;
        }

        if let Some(ip_family) = ip_family {
            config.ip_family = ip_family;
        }

        if let Some(user_agent) = user_agent {
            config.user_agent = Some(user_agent);
        }

        if headers.is_some() {
            config.headers = headers;
        }
    });

    match args.command {
        cli::Commands::DefConfig {
            repositories,
        } => generate_default_config(repositories.as_slice())?,
        cli::Commands::Recipe {
            action,
        } => recipe::handle_recipe_action(action)?,
        cli::Commands::Config {
            action: Some(action),
            ..
        } => handle_config_action(action)?,
        cli::Commands::Config {
            action: None,
            edit,
            migrate,
        } => handle_config(edit, migrate)?,
        command => {
            config::init()?;
            soar_dl::forge::set_instance_token_vars(
                get_config().forge_tokens.clone().unwrap_or_default(),
            );

            if let Some(ref profile) = args.profile {
                set_current_profile(profile)?;
            }

            setup_required_paths()?;

            let (ctx, progress_guard) = create_context_for(answers_with_document(&command));
            let mut run_exit_code = None;

            match command {
                cli::Commands::Install {
                    packages,
                    force,
                    keep,
                    yes,
                    portable,
                    portable_home,
                    portable_config,
                    portable_share,
                    portable_cache,
                    no_notes,
                    binary_only,
                    no_desktop,
                    integrate,
                    ask,
                    no_verify,
                    no_arch_check,
                    name,
                    version,
                    pkg_type,
                    show,
                } => {
                    let portable = portable.map(|p| p.unwrap_or_default());
                    let portable_home = portable_home.map(|p| p.unwrap_or_default());
                    let portable_config = portable_config.map(|p| p.unwrap_or_default());
                    let portable_share = portable_share.map(|p| p.unwrap_or_default());
                    let portable_cache = portable_cache.map(|p| p.unwrap_or_default());

                    install_packages(
                        &ctx,
                        &packages,
                        force,
                        keep,
                        yes,
                        portable,
                        portable_home,
                        portable_config,
                        portable_share,
                        portable_cache,
                        no_notes,
                        binary_only,
                        no_desktop,
                        integrate,
                        ask,
                        no_verify,
                        no_arch_check,
                        name,
                        version,
                        pkg_type,
                        show,
                    )
                    .await?;
                }
                cli::Commands::Search {
                    query,
                    case_sensitive,
                    exact,
                    limit,
                } => {
                    search_packages(&ctx, query, case_sensitive, exact, limit).await?;
                }
                cli::Commands::Query {
                    query,
                } => {
                    query_package(&ctx, query).await?;
                }
                cli::Commands::Remove {
                    packages,
                    yes,
                    all,
                } => {
                    remove_packages(&ctx, &packages, yes, all).await?;
                }
                cli::Commands::Sync => {
                    ctx.sync().await?;
                }
                cli::Commands::Update {
                    packages,
                    keep,
                    ask,
                    check,
                    no_verify,
                } => {
                    update_packages(&ctx, packages, keep, ask, check, no_verify).await?;
                }
                cli::Commands::ListInstalledPackages {
                    repo_name,
                    count,
                } => {
                    list_installed_packages(&ctx, repo_name, count).await?;
                }
                cli::Commands::ListPackages {
                    repo_name,
                } => {
                    list_packages(&ctx, repo_name).await?;
                }
                cli::Commands::Run {
                    yes,
                    no_verify,
                    command,
                    repo_name,
                } => {
                    let code =
                        run_package(&ctx, command.as_ref(), yes, no_verify, repo_name.as_deref())
                            .await?;
                    if code != 0 {
                        run_exit_code = Some(code);
                    }
                }
                cli::Commands::Use {
                    package_name,
                } => {
                    use_alternate_package(&ctx, &package_name).await?;
                }
                cli::Commands::Download {
                    links,
                    yes,
                    output,
                    regexes,
                    globs,
                    match_keywords,
                    exclude_keywords,
                    github,
                    gitlab,
                    codeberg,
                    gitea,
                    ghcr,
                    exact_case,
                    extract,
                    extract_dir,
                    skip_existing,
                    force_overwrite,
                    connections,
                } => {
                    let progress_callback: Arc<dyn Fn(soar_dl::types::Progress) + Send + Sync> = {
                        let pb: Arc<Mutex<Option<ProgressBar>>> = Arc::new(Mutex::new(None));
                        Arc::new(move |state| {
                            let mut guard = pb.lock().unwrap();
                            let bar = guard.get_or_insert_with(|| create_download_job(""));
                            handle_download_progress(state, bar);
                        })
                    };
                    let regexes = create_regex_patterns(regexes)?;
                    let globs = globs.unwrap_or_default();
                    let match_keywords = match_keywords.unwrap_or_default();
                    let exclude_keywords = exclude_keywords.unwrap_or_default();

                    let connections = connections
                        .or(get_config().download_concurrency)
                        .unwrap_or(8);
                    let context = DownloadContext {
                        regexes,
                        globs,
                        match_keywords,
                        exclude_keywords,
                        output: output.clone(),
                        yes,
                        progress_callback: progress_callback.clone(),
                        exact_case,
                        extract,
                        extract_dir,
                        skip_existing,
                        force_overwrite,
                        connections,
                    };

                    download(context, links, github, gitlab, codeberg, gitea, ghcr).await?;
                }
                cli::Commands::Health => display_health(&ctx).await?,
                cli::Commands::Repo {
                    action,
                } => {
                    repo::handle_repo_action(&ctx, action)?;
                }
                cli::Commands::PluginManifest => {
                    let profiles: Vec<String> = get_config().profile.keys().cloned().collect();
                    utils::ignore_broken_pipe(
                        std::io::stdout()
                            .write_all(plugin_manifest::manifest(&profiles).as_bytes()),
                    );
                }
                cli::Commands::Url {
                    url,
                    register,
                } => {
                    url_handler::handle(&ctx, url, register).await?;
                }
                cli::Commands::Env => {
                    let config = get_config();
                    let paths = json_output::EnvJson {
                        config: entry::settings_file()
                            .map(|file| file.path().to_path_buf())
                            .unwrap_or_else(|_| entry::path())
                            .display()
                            .to_string(),
                        packages_config: soar_config::packages::PackagesConfig::resolve_path(None)?
                            .display()
                            .to_string(),
                        bin: config.get_bin_path()?.display().to_string(),
                        db: config.get_db_path()?.display().to_string(),
                        cache: config.get_cache_path()?.display().to_string(),
                        packages: config.get_packages_path(None)?.display().to_string(),
                        repositories: config.get_repositories_path()?.display().to_string(),
                    };

                    if utils::json_enabled() {
                        json_output::emit(&paths)?;
                    } else {
                        let name = |suffix| path_env_var(suffix, config.is_system());
                        info!("{}={}", name("CONFIG"), paths.config);
                        info!("{}={}", name("PACKAGES_CONFIG"), paths.packages_config);
                        info!("{}={}", name("BIN"), paths.bin);
                        info!("{}={}", name("DB"), paths.db);
                        info!("{}={}", name("CACHE"), paths.cache);
                        info!("{}={}", name("PACKAGES"), paths.packages);
                        info!("{}={}", name("REPOSITORIES"), paths.repositories);
                    }
                }
                #[cfg(feature = "self")]
                cli::Commands::SelfCmd {
                    action,
                } => {
                    process_self_action(&action).await?;
                }
                cli::Commands::Clean {
                    cache,
                    broken_symlinks,
                    broken,
                } => {
                    let unspecified = !cache && !broken_symlinks && !broken;
                    if unspecified || cache {
                        cleanup_cache()?;
                    }
                    if unspecified || broken_symlinks {
                        remove_broken_symlinks(&ctx)?;
                    }
                    if unspecified || broken {
                        remove_broken_packages(&ctx).await?;
                    }
                }
                cli::Commands::Config {
                    ..
                } => unreachable!("handled before the configuration loads"),
                cli::Commands::Apply {
                    prune,
                    dry_run,
                    yes,
                    packages_config,
                    no_verify,
                    only_system,
                } => {
                    apply_packages(
                        &ctx,
                        prune,
                        dry_run,
                        yes,
                        packages_config,
                        no_verify,
                        only_system,
                    )
                    .await?;
                }
                cli::Commands::DefPackages => {
                    soar_config::packages::generate_default_packages_config()?;
                }
                cli::Commands::Json2Db {
                    input,
                    output,
                    repo,
                } => {
                    json_to_db(&input, &output, repo.as_deref())?;
                }
                cli::Commands::Completions {
                    shell,
                } => {
                    let mut cmd = cli::Args::command();
                    let mut script = Vec::new();
                    clap_complete::generate(shell, &mut cmd, "soar", &mut script);
                    utils::ignore_broken_pipe(std::io::stdout().write_all(&script));
                }
                _ => unreachable!(),
            }

            // Drop context first to close the event channel, then join the
            // progress handler thread so remaining events are fully drained.
            drop(ctx);
            if let Some(guard) = progress_guard {
                guard.finish();
            }
            crate::progress::stop();

            if let Some(code) = run_exit_code {
                std::process::exit(code);
            }
        }
    }

    Ok(())
}

#[tokio::main]
async fn main() {
    miette::set_hook(Box::new(|_| {
        let mut opts = miette::MietteHandlerOpts::new()
            .terminal_links(true)
            .unicode(true)
            .context_lines(2);
        if !utils::color_enabled() {
            opts = opts.color(false);
        }
        Box::new(opts.build())
    }))
    .ok();

    if let Err(err) = handle_cli().await {
        utils::errln!("{:?}", miette::Report::new(err));
        // Anything driving soar reads the exit code to know whether the work
        // happened, so a failure has to say so.
        std::process::exit(1);
    }
}

#[cfg(test)]
#[path = "main_tests.rs"]
mod tests;
