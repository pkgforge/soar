// clap derives the large frames, which only matter in unoptimized builds.
#![allow(unknown_lints, clippy::large_unopt_stack_frames)]

use clap::{ArgAction, Parser, Subcommand, ValueHint};
use clap_complete::Shell;

use crate::utils::parse_default_repos_arg;

fn parse_connections(value: &str) -> Result<usize, String> {
    value
        .parse::<std::num::NonZeroUsize>()
        .map(std::num::NonZeroUsize::get)
        .map_err(|_| "connections must be a positive integer".to_string())
}

#[derive(Parser)]
#[command(
    author,
    version,
    about,
    help_template = "{before-help}{name} {version}
{author-with-newline}{about-with-newline}
{usage-heading} {usage}

{all-args}{after-help}",
    arg_required_else_help = true
)]
pub struct Args {
    /// Set output verbosity
    #[arg(short = 'v', long, action = ArgAction::Count, global = true)]
    pub verbose: u8,

    /// Suppress outputs
    #[arg(short, long, global = true)]
    pub quiet: bool,

    /// Output as json
    #[arg(short, long, global = true)]
    pub json: bool,

    /// Disable colors in output
    #[arg(long, global = true)]
    pub no_color: bool,

    /// Disable progress bar
    #[arg(long, global = true)]
    pub no_progress: bool,

    /// Set current profile
    #[arg(short, long, global = true)]
    pub profile: Option<String>,

    /// Provide custom config file
    #[arg(short, long, global = true)]
    pub config: Option<String>,

    /// Set proxy
    #[arg(required = false, long, short = 'P', global = true)]
    pub proxy: Option<String>,

    /// Set request headers
    #[arg(required = false, long, short = 'H', global = true)]
    pub header: Option<Vec<String>>,

    /// Set user agent
    #[arg(required = false, long, short = 'A', global = true)]
    pub user_agent: Option<String>,

    /// Connect over IPv4 only
    #[arg(long, short = '4', global = true, conflicts_with = "ipv6")]
    pub ipv4: bool,

    /// Connect over IPv6 only
    #[arg(long, short = '6', global = true)]
    pub ipv6: bool,

    /// Manage system-wide packages (requires root)
    #[arg(long, short = 'S', global = true)]
    pub system: bool,

    #[clap(subcommand)]
    pub command: Commands,
}

#[derive(Subcommand)]
pub enum RecipeAction {
    /// Check recipes and their pins, offline
    Check {
        /// The root of the repository
        #[arg(long, default_value = ".", value_hint = ValueHint::DirPath)]
        root: std::path::PathBuf,
        /// Treat every warning, such as a missing hash or a stale interface, as an
        /// error
        #[arg(long)]
        strict: bool,
        /// Packages to check, every package when none is given
        packages: Vec<String>,
    },
    /// Write the index of a repository for one platform, offline
    Index {
        /// The root of the repository
        #[arg(long, default_value = ".", value_hint = ValueHint::DirPath)]
        root: std::path::PathBuf,
        /// The platform to index, such as `x86_64-linux`
        #[arg(long)]
        arch: String,
        /// Where the texts in `licenses/` are published, to attach them to
        /// packages under those licences
        #[arg(long)]
        licenses_url: Option<String>,
        /// Where to write the index, standard output when not given
        #[arg(short, long, value_hint = ValueHint::FilePath)]
        output: Option<std::path::PathBuf>,
    },
    /// Write the host interfaces that editors use to check recipes
    Interface {
        /// The root of the repository
        #[arg(long, default_value = ".", value_hint = ValueHint::DirPath)]
        root: std::path::PathBuf,
    },
    /// Pin the current release of packages: download, hash and measure it
    Resolve {
        /// The root of the repository
        #[arg(long, default_value = ".", value_hint = ValueHint::DirPath)]
        root: std::path::PathBuf,
        /// Resolve the current release again even when it is pinned
        #[arg(long)]
        force: bool,
        /// How many packages to resolve at once
        #[arg(long, default_value_t = 4, value_parser = clap::value_parser!(u16).range(1..=64))]
        jobs: u16,
        /// Packages to resolve, every package when none is given
        packages: Vec<String>,
    },
    /// Download what the newest pin of each package names and check it
    /// still matches, with every install path present
    Verify {
        /// The root of the repository
        #[arg(long, default_value = ".", value_hint = ValueHint::DirPath)]
        root: std::path::PathBuf,
        /// How many packages to verify at once
        #[arg(long, default_value_t = 4, value_parser = clap::value_parser!(u16).range(1..=64))]
        jobs: u16,
        /// Packages to verify, every package when none is given
        packages: Vec<String>,
    },
    /// Write a recipe for a GitHub project and pin its current release
    New {
        /// The root of the repository
        #[arg(long, default_value = ".", value_hint = ValueHint::DirPath)]
        root: std::path::PathBuf,
        /// The package name
        name: String,
        /// The GitHub repository, as `owner/name`
        repo: String,
        /// The id of a maintainer in `maintainers.stav`
        #[arg(short, long = "maintainer", required = true)]
        maintainers: Vec<String>,
        /// The SPDX licence expression, when the repository names none
        #[arg(long)]
        license: Option<String>,
        /// The description, when the repository has none
        #[arg(long)]
        description: Option<String>,
    },
}

#[derive(Subcommand)]
pub enum RepoAction {
    /// Add a new repository
    Add {
        /// Repository name
        name: String,
        /// Repository metadata URL
        url: String,
        /// Base64-encoded public key for signature verification
        #[arg(long)]
        pubkey: Option<String>,
        /// Whether the repository is enabled
        #[arg(long)]
        enabled: Option<bool>,
        /// Enable desktop integration
        #[arg(long)]
        desktop_integration: Option<bool>,
        /// Enable signature verification
        #[arg(long)]
        signature_verification: Option<bool>,
        /// Sync interval (e.g., "1h", "12h", "1d")
        #[arg(long)]
        sync_interval: Option<String>,
    },
    /// Update an existing repository
    Update {
        /// Repository name
        name: String,
        /// Repository metadata URL
        #[arg(long)]
        url: Option<String>,
        /// Base64-encoded public key for signature verification
        #[arg(long)]
        pubkey: Option<String>,
        /// Whether the repository is enabled
        #[arg(long)]
        enabled: Option<bool>,
        /// Enable desktop integration
        #[arg(long)]
        desktop_integration: Option<bool>,
        /// Enable signature verification
        #[arg(long)]
        signature_verification: Option<bool>,
        /// Sync interval (e.g., "1h", "12h", "1d")
        #[arg(long)]
        sync_interval: Option<String>,
    },
    /// Remove a repository
    #[clap(visible_alias = "del")]
    Remove {
        /// Repository name
        name: String,
    },
    /// List configured repositories
    #[clap(visible_alias = "ls")]
    List,
}

#[derive(Subcommand)]
pub enum ConfigAction {
    /// Print the value of a setting, such as `settings.parallel`
    Get {
        /// The dotted path of the setting, such as `repository.soarpkgs.enabled`
        key: String,
    },
    /// Change a setting in soar.stav where it is declared, or add it
    Set {
        /// The dotted path of the setting, such as `settings.paths.bin`
        key: String,
        /// The new value, such as `4`, `true`, `minimal` or `~/bin`
        #[arg(allow_hyphen_values = true)]
        value: String,
    },
    /// Remove a setting from soar.stav, so that it has its default again
    Unset {
        /// The dotted path of the setting, such as `settings.parallel`
        key: String,
    },
}

#[derive(Subcommand)]
pub enum SelfAction {
    /// Update soar
    Update {
        /// Skip confirmation prompt
        #[arg(long, short = 'y')]
        yes: bool,
    },
    /// Uninstall soar
    Uninstall,
}

#[derive(Subcommand)]
pub enum Commands {
    /// Print the configuration file, or read and change one setting
    #[command(args_conflicts_with_subcommands = true)]
    Config {
        #[command(subcommand)]
        action: Option<ConfigAction>,

        /// Open the configuration file in editor
        /// Optional value can be passed to set as editor (default is $EDITOR)
        #[arg(required = false, short, long, conflicts_with = "migrate")]
        edit: Option<Option<String>>,

        /// Move config.toml and packages.toml into soar.stav, keeping each as
        /// a .bak file
        #[arg(long)]
        migrate: bool,
    },

    /// Install packages
    #[command(arg_required_else_help = true)]
    #[clap(name = "install", visible_alias = "i", visible_alias = "add")]
    Install {
        /// Packages to install
        #[arg(required = true)]
        packages: Vec<String>,

        /// Whether to force install the package
        #[arg(required = false, short, long)]
        force: bool,

        /// Keep the other installed versions of the package
        #[arg(required = false, short, long)]
        keep: bool,

        /// Skip all prompts and use first
        #[arg(required = false, short, long)]
        yes: bool,

        /// Set portable dir for home & config
        #[arg(
            required = false,
            long, num_args = 0..=1,
            value_hint = ValueHint::AnyPath
        )]
        portable: Option<Option<String>>,

        /// Set portable home
        #[arg(
            required = false,
            long, num_args = 0..=1,
            value_hint = ValueHint::AnyPath,
            conflicts_with = "portable"
        )]
        portable_home: Option<Option<String>>,

        /// Set portable config
        #[arg(
            required = false,
            long, num_args = 0..=1,
            value_hint = ValueHint::AnyPath,
            conflicts_with = "portable"
        )]
        portable_config: Option<Option<String>>,

        /// Set portable share
        #[arg(
            required = false,
            long, num_args = 0..=1,
            value_hint = ValueHint::AnyPath,
            conflicts_with = "portable"
        )]
        portable_share: Option<Option<String>>,

        /// Set portable cache
        #[arg(
            required = false,
            long, num_args = 0..=1,
            value_hint = ValueHint::AnyPath,
            conflicts_with = "portable"
        )]
        portable_cache: Option<Option<String>>,

        /// Don't display notes
        #[arg(required = false, long)]
        no_notes: bool,

        /// Exclude log, build/spec files, and desktop integration files
        ///
        /// Note: This won't prevent desktop integration
        #[arg(required = false, long)]
        binary_only: bool,

        /// Give the package no desktop entries or icons
        ///
        /// For an app that registers its own. Updates of the package keep this.
        #[arg(required = false, long)]
        no_desktop: bool,

        /// Integrate local files where they are instead of copying them
        ///
        /// The file is linked into soar's bin dir, desktop entries and icons.
        /// Removing the package leaves the file itself alone.
        #[arg(required = false, long)]
        integrate: bool,

        /// Ask for confirmation before installation
        #[arg(required = false, long, short)]
        ask: bool,

        /// Skip checksum verification
        #[arg(required = false, long)]
        no_verify: bool,

        /// Install a package built for a machine this system does not run
        ///
        /// For a system that runs it through an emulator, such as qemu with
        /// binfmt_misc.
        #[arg(required = false, long)]
        no_arch_check: bool,

        /// Override package name (for URL installs)
        #[arg(required = false, long)]
        name: Option<String>,

        /// Override version (for URL installs)
        #[arg(required = false, long)]
        version: Option<String>,

        /// Override package type (for URL installs, e.g., appimage, flatimage, archive)
        #[arg(required = false, long)]
        pkg_type: Option<String>,

        /// Show all available variants for interactive selection
        #[arg(required = false, long)]
        show: bool,
    },

    /// Search package
    #[command(arg_required_else_help = true)]
    #[clap(name = "search", visible_alias = "s", visible_alias = "find")]
    Search {
        /// Query to search
        #[arg(required = true)]
        query: String,

        /// Case sensitive search
        #[arg(required = false, long)]
        case_sensitive: bool,

        /// Match the whole package name only
        #[arg(required = false, long)]
        exact: bool,

        /// Limit number of result
        #[arg(required = false, long)]
        limit: Option<usize>,
    },

    /// Query package info
    #[command(arg_required_else_help = true)]
    #[clap(name = "query", visible_alias = "Q")]
    Query {
        /// Package to query
        #[arg(required = true)]
        query: String,
    },

    /// Remove packages
    #[command(arg_required_else_help = true)]
    #[clap(name = "remove", visible_alias = "r", visible_alias = "del")]
    Remove {
        /// Packages to remove
        #[arg(required = true)]
        packages: Vec<String>,

        /// Skip prompts and use first match
        #[arg(required = false, short, long)]
        yes: bool,

        /// Remove all installed variants matching the given selectors
        #[arg(required = false, long)]
        all: bool,
    },

    /// Sync with remote metadata
    #[clap(name = "sync", visible_alias = "S", visible_alias = "fetch")]
    Sync,

    /// Update packages
    #[clap(name = "update", visible_alias = "u", visible_alias = "upgrade")]
    Update {
        /// Packages to update, by name or family/name@version:repo
        #[arg(required = false)]
        packages: Option<Vec<String>>,

        /// Keep old version
        #[arg(required = false, short, long)]
        keep: bool,

        /// Ask for confirmation before update
        #[arg(required = false, long, short)]
        ask: bool,

        /// Report what would be updated, without updating anything
        #[arg(required = false, long, conflicts_with_all = ["ask", "keep", "no_verify"])]
        check: bool,

        /// Skip checksum verification
        #[arg(required = false, long)]
        no_verify: bool,
    },

    /// Show info about installed packages
    #[clap(name = "info", visible_alias = "list-installed")]
    ListInstalledPackages {
        /// Repository to get installed packages for
        #[arg(required = false, long, short)]
        repo_name: Option<String>,

        /// Only show the unique package install count
        #[arg(required = false, long)]
        count: bool,
    },

    /// List all available packages
    #[clap(name = "list", visible_alias = "ls")]
    ListPackages {
        /// Which repository to get the packages from
        #[arg(required = false)]
        repo_name: Option<String>,
    },

    /// Run packages without installing to PATH
    #[command(arg_required_else_help = true)]
    #[clap(name = "run", visible_alias = "exec", visible_alias = "execute")]
    Run {
        /// Skip all prompts and use first
        #[arg(required = false, short, long)]
        yes: bool,

        /// Skip checksum verification before running
        #[arg(required = false, long)]
        no_verify: bool,

        /// Command to execute
        #[arg(required = true)]
        command: Vec<String>,

        /// Repo name
        #[arg(required = false, short, long)]
        repo_name: Option<String>,
    },

    /// Use package from different family
    #[command(arg_required_else_help = true)]
    #[clap(name = "use")]
    Use {
        /// The package name to use alternative package for
        #[arg(required = true)]
        package_name: String,
    },

    /// Download arbitrary files
    #[command(arg_required_else_help = true)]
    #[clap(name = "download", visible_alias = "dl")]
    Download {
        /// Links to files
        #[arg(required = false)]
        links: Vec<String>,

        /// Automatically answer 'yes' to all prompts
        /// Skips user interaction and uses default or first options
        #[arg(required = false, short, long)]
        yes: bool,

        /// Output file path
        #[arg(required = false, short, long, value_hint = ValueHint::AnyPath)]
        output: Option<String>,

        /// Regex to select the asset. Only works for forge downloads
        #[arg(required = false, short = 'r', long = "regex")]
        regexes: Option<Vec<String>>,

        /// Glob to select the asset.
        #[arg(required = false, short = 'g', long = "glob")]
        globs: Option<Vec<String>>,

        /// Check if the asset contains given string
        #[arg(required = false, short, long = "match")]
        match_keywords: Option<Vec<String>>,

        /// Exclude assets that contain the given string
        #[arg(required = false, short, long = "exclude")]
        exclude_keywords: Option<Vec<String>>,

        /// Github project
        #[arg(required = false, long)]
        github: Vec<String>,

        /// Gitlab project
        #[arg(required = false, long)]
        gitlab: Vec<String>,

        /// Codeberg project
        #[arg(required = false, long)]
        codeberg: Vec<String>,

        /// Gitea or Forgejo repository URL, such as
        /// https://git.example.com/owner/repo
        #[arg(required = false, long, visible_alias = "forgejo")]
        gitea: Vec<String>,

        /// OCI reference
        #[arg(required = false, long)]
        ghcr: Vec<String>,

        /// Whether to use exact case matching for keywords
        #[arg(required = false, long)]
        exact_case: bool,

        /// Extract supported archive automatically
        #[arg(required = false, long)]
        extract: bool,

        /// Directory where to extract the archive
        #[arg(required = false, long)]
        extract_dir: Option<String>,

        /// Reuse matching files and resume partial downloads, even with --yes
        #[arg(long, conflicts_with = "force_overwrite")]
        skip_existing: bool,

        /// Replace existing downloads without prompting
        #[arg(required = false, long)]
        force_overwrite: bool,

        /// Connections per HTTP or OCI blob download (must be positive).
        /// OCI manifest layers use separate single-stream downloads.
        #[arg(required = false, long, value_parser = parse_connections)]
        connections: Option<usize>,
    },

    /// Health check
    #[clap(name = "health")]
    Health,

    /// Write a soar.stav that documents every setting
    #[clap(name = "defconfig")]
    DefConfig {
        /// Enable only selected repositories
        #[arg(
            required = false,
            short,
            long,
            num_args = 0..,
            value_delimiter = ',',
            value_parser = parse_default_repos_arg
        )]
        repositories: Vec<String>,
    },

    /// Manage repositories
    #[command(arg_required_else_help = true)]
    #[clap(name = "repo", visible_alias = "repository")]
    Repo {
        #[clap(subcommand)]
        action: RepoAction,
    },

    /// Work on a repository of package recipes
    #[command(arg_required_else_help = true)]
    #[clap(name = "recipe")]
    Recipe {
        #[clap(subcommand)]
        action: RecipeAction,
    },

    /// View env
    #[clap(name = "env")]
    Env,

    /// Print how a frontend should drive this soar
    #[clap(name = "plugin-manifest")]
    PluginManifest,

    /// Act on a soar:// link, or register soar as its handler
    #[command(arg_required_else_help = true)]
    #[clap(name = "url")]
    Url {
        /// The soar:// link to act on
        #[arg(required = false, conflicts_with = "register")]
        url: Option<String>,

        /// Register soar as the handler for soar:// links
        #[arg(required = false, long)]
        register: bool,
    },

    /// Garbage collection
    #[clap(name = "clean")]
    Clean {
        /// Clean cache
        #[arg(required = false, long)]
        cache: bool,

        /// Clean broken symlinks
        #[arg(required = false, long)]
        broken_symlinks: bool,

        /// Clean broken packages
        #[arg(required = false, long)]
        broken: bool,
    },

    /// Modify the soar installation
    #[cfg(feature = "self")]
    #[command(arg_required_else_help = true)]
    #[clap(name = "self")]
    SelfCmd {
        #[clap(subcommand)]
        action: SelfAction,
    },

    /// Apply declarative package configuration
    #[clap(name = "apply")]
    Apply {
        /// Remove packages that are not declared.
        /// The system-wide pass keeps whatever /etc/soar/soar.stav declares.
        #[arg(required = false, long)]
        prune: bool,

        /// Show what would be done without making changes
        #[arg(required = false, long)]
        dry_run: bool,

        /// Skip confirmation prompts
        #[arg(required = false, short, long)]
        yes: bool,

        /// The file that declares the packages (default: ~/.config/soar/soar.stav)
        #[arg(required = false, long = "packages", value_hint = ValueHint::FilePath)]
        packages_config: Option<String>,

        /// Skip checksum verification
        #[arg(required = false, long)]
        no_verify: bool,

        /// In system mode, apply only the packages marked `system = true`.
        /// Used when `soar apply` hands its system-wide packages to a
        /// privileged pass over the same file.
        #[arg(required = false, long)]
        only_system: bool,
    },

    /// Write a soar.stav to declare packages in
    #[clap(name = "defpackages")]
    DefPackages,

    /// Generate shell completions
    #[clap(name = "completions")]
    Completions {
        /// Shell to generate completions for
        #[arg(value_enum)]
        shell: Shell,
    },

    /// Convert JSON metadata to SQLite database
    #[clap(name = "json2db")]
    Json2Db {
        /// Path to input JSON metadata file
        #[arg(required = true, value_hint = ValueHint::FilePath)]
        input: String,

        /// Path to output SQLite database file
        #[arg(required = true, value_hint = ValueHint::FilePath)]
        output: String,

        /// Repository name (default: "custom")
        #[arg(short, long)]
        repo: Option<String>,
    },
}

#[cfg(test)]
#[path = "cli_tests.rs"]
mod tests;
