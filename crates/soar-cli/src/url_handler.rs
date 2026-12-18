//! Handling of `soar://` links.
//!
//! Any web page can send the browser here, so a link is untrusted input that
//! reached the machine without the user typing anything: it is matched against
//! an allowlist and confirmed on a terminal before soar acts on it.

use std::{
    env, fs,
    io::IsTerminal,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Command,
    sync::OnceLock,
};

use nu_ansi_term::Color::{Blue, Yellow};
use regex::Regex;
use soar_core::{
    SoarResult,
    error::{ErrorContext, SoarError},
};
use soar_operations::SoarContext;
use soar_utils::path::xdg_data_home;
use tracing::info;

use crate::{
    install::install_packages,
    utils::{Colored, interactive_ask, is_yes, json_enabled, outln},
};

const MAX_URL_LEN: usize = 512;

const DESKTOP_FILE_NAME: &str = "soar-url-handler.desktop";
const SCHEME_MIME: &str = "x-scheme-handler/soar";

/// The entry a package would ship, which registering rewrites for one user.
const DESKTOP_ENTRY: &str = include_str!("../assets/soar-url-handler.desktop");

/// The line in it that names the soar to run. A test keeps the two in step.
const PACKAGED_EXEC: &str = "Exec=soar url %u";

/// Guards against searching for a terminal again inside the one just opened.
const IN_TERMINAL: &str = "SOAR_URL_IN_TERMINAL";

/// How each terminal takes a command to run, since they never agreed on a flag.
const TERMINALS: &[(&str, &[&str])] = &[
    ("xdg-terminal-exec", &[]),
    ("wezterm", &["start", "--"]),
    ("ghostty", &["-e"]),
    ("kitty", &[]),
    ("foot", &[]),
    ("alacritty", &["-e"]),
    ("wterm", &["-e"]),
    ("konsole", &["-e"]),
    ("ptyxis", &["--"]),
    ("gnome-terminal", &["--"]),
    ("xfce4-terminal", &["-x"]),
    ("st", &["-e"]),
    ("urxvt", &["-e"]),
    ("xterm", &["-e"]),
];

#[derive(Debug, PartialEq, Eq)]
pub enum UrlRequest {
    /// Install a package, given as a normal `family/name@version:repo` query.
    Install(String),
}

fn invalid(reason: &str) -> SoarError {
    SoarError::Custom(format!("Invalid soar:// URL: {reason}"))
}

/// Parse a `soar://` URL, rejecting anything outside the allowlist rather
/// than trying to sanitize it.
pub fn parse(url: &str) -> SoarResult<UrlRequest> {
    if url.len() > MAX_URL_LEN {
        return Err(invalid("too long"));
    }

    // Schemes are case-insensitive.
    let (_, rest) = url
        .split_once("://")
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("soar"))
        .ok_or_else(|| invalid("expected a soar:// link"))?;

    // Nothing in the allowlist needs escaping, so an escape is only ever an
    // attempt to smuggle something past it.
    if rest.contains(['%', '?', '#']) {
        return Err(invalid("escapes and query strings are not accepted"));
    }

    let (action, spec) = rest
        .split_once('/')
        .ok_or_else(|| invalid("expected soar://install/<package>"))?;
    let spec = spec.trim_end_matches('/');

    match action {
        "install" => {
            validate_spec(spec)?;
            Ok(UrlRequest::Install(spec.to_string()))
        }
        other => Err(invalid(&format!("unknown action `{other}`"))),
    }
}

/// A segment cannot start with `-`, so no part of a link can reach soar
/// looking like a flag.
fn validate_spec(spec: &str) -> SoarResult<()> {
    static SPEC_RE: OnceLock<Regex> = OnceLock::new();
    let re = SPEC_RE.get_or_init(|| {
        Regex::new(
            r"(?x)
            ^
            (?:[A-Za-z0-9][A-Za-z0-9._+-]*/)?   # optional family
            [A-Za-z0-9][A-Za-z0-9._+-]*         # name
            (?:@[A-Za-z0-9][A-Za-z0-9._+-]*)?   # optional version
            (?::[A-Za-z0-9][A-Za-z0-9._-]*)?    # optional repo
            $
            ",
        )
        .unwrap()
    });

    if spec.is_empty() {
        return Err(invalid("no package given"));
    }
    if !re.is_match(spec) {
        return Err(invalid(&format!("`{spec}` is not a package query")));
    }
    Ok(())
}

/// Encode a path for the `Exec` key.
///
/// Two layers apply: `%` starts a field code, so a literal one doubles, and
/// inside quotes a backslash guards `"`, a backtick, `$` and itself, which the
/// desktop-entry string layer then escapes a second time.
fn escape_exec(exe: &str) -> String {
    const RESERVED: &str = " \t\n\"'\\><~|&;$*?#()`";

    let exe = exe.replace('%', "%%");
    // Quoted only when it has to be: xdg-open's generic fallback resolves the
    // Exec path with a plain `command -v` and finds nothing behind quotes.
    if !exe.contains(|c| RESERVED.contains(c)) {
        return exe;
    }

    let mut out = String::with_capacity(exe.len() + 2);
    out.push('"');
    for c in exe.chars() {
        match c {
            '\\' => out.push_str(r"\\\\"),
            '"' | '`' | '$' => {
                out.push_str(r"\\");
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The shipped entry, pointed at the soar doing the registering rather than at
/// whichever one `PATH` happens to hold.
fn desktop_entry(exe: &str) -> String {
    let exec = format!("Exec={} url %u", escape_exec(exe));
    DESKTOP_ENTRY.replace(PACKAGED_EXEC, &exec)
}

fn find_terminal() -> Option<(String, Vec<String>)> {
    let known = |name: &str| {
        TERMINALS
            .iter()
            .find(|(term, _)| *term == name)
            .map(|(_, args)| args.iter().map(|a| a.to_string()).collect::<Vec<_>>())
    };

    if let Some(preferred) = env::var_os("TERMINAL") {
        let preferred = preferred.to_string_lossy().into_owned();
        let base = preferred
            .rsplit('/')
            .next()
            .unwrap_or(&preferred)
            .to_string();
        // An unknown terminal still gets a try: `-e` is the common form.
        let args = known(&base).unwrap_or_else(|| vec!["-e".to_string()]);
        if which(&preferred).is_some() {
            return Some((preferred, args));
        }
    }

    TERMINALS.iter().find_map(|(term, args)| {
        which(term).map(|path| (path, args.iter().map(|a| a.to_string()).collect()))
    })
}

fn is_executable(path: &Path) -> bool {
    fs::metadata(path)
        .map(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

fn which(name: &str) -> Option<String> {
    if name.contains('/') {
        return is_executable(Path::new(name)).then(|| name.to_string());
    }
    env::var_os("PATH").and_then(|paths| {
        env::split_paths(&paths)
            .map(|dir| dir.join(name))
            .find(|candidate| is_executable(candidate))
            .map(|candidate| candidate.to_string_lossy().into_owned())
    })
}

/// Re-run soar inside a terminal, which a link from a browser has none of.
fn relaunch_in_terminal(url: &str) -> SoarResult<()> {
    let exe = env::current_exe()
        .map_err(|e| SoarError::Custom(format!("Failed to get current executable path: {e}")))?;

    let Some((terminal, args)) = find_terminal() else {
        // Nothing is watching stderr when a browser starts this.
        let _ = Command::new("notify-send")
            .args(["Soar", "No terminal found to open the soar:// link in"])
            .status();
        return Err(SoarError::Custom(
            "No terminal found to open the soar:// link in".into(),
        ));
    };

    Command::new(&terminal)
        .args(&args)
        .arg(exe)
        .args(["url", url])
        .env(IN_TERMINAL, "1")
        .spawn()
        .with_context(|| format!("starting {terminal}"))?;
    Ok(())
}

/// Register soar as the handler for `soar://` links for the current user.
pub fn register() -> SoarResult<PathBuf> {
    let exe = env::current_exe()
        .map_err(|e| SoarError::Custom(format!("Failed to get current executable path: {e}")))?;
    let dir = xdg_data_home().join("applications");
    fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;

    let path = dir.join(DESKTOP_FILE_NAME);
    fs::write(&path, desktop_entry(&exe.to_string_lossy()))
        .with_context(|| format!("writing {}", path.display()))?;

    // Best-effort: the entry is already in place without them.
    let _ = Command::new("update-desktop-database").arg(&dir).status();
    let _ = Command::new("xdg-mime")
        .args(["default", DESKTOP_FILE_NAME, SCHEME_MIME])
        .status();

    Ok(path)
}

/// Act on a `soar://` link, or register soar as their handler.
pub async fn handle(ctx: &SoarContext, url: Option<String>, register_only: bool) -> SoarResult<()> {
    // The prompt writes straight to stdout, so there is no coherent document to
    // be had here. Refuse rather than hand back a stream with a question in it.
    if json_enabled() {
        return Err(SoarError::Custom("soar url has no JSON output".into()));
    }

    if register_only {
        let path = register()?;
        info!("Registered soar for soar:// links: {}", path.display());
        return Ok(());
    }

    let url = url.ok_or_else(|| {
        SoarError::Custom("Pass a soar:// link, or --register to handle them".into())
    })?;
    let UrlRequest::Install(spec) = parse(&url)?;

    // Started from a browser there is nowhere to ask, so get a terminal first.
    if !std::io::stdin().is_terminal() && env::var_os(IN_TERMINAL).is_none() {
        return relaunch_in_terminal(&url);
    }

    // Printed rather than logged: this is the context for the prompt below, and
    // `--quiet` or `--json` would filter it out while leaving the prompt behind.
    // The browser never says which page sent the link, so it claims no more.
    outln!("\n{}\n", Colored(Blue, "Install request from a link"));
    outln!("    {}\n", Colored(Yellow, &spec));
    outln!("A page you opened asked for this, rather than you typing it.");
    outln!("Continue only if you trust where the link came from.");

    let answer = interactive_ask(&format!("\nInstall {spec}? [y/N]: "))?;
    if !is_yes(&answer) {
        info!("Aborted");
        return wait_for_close();
    }

    let result = install_packages(
        ctx,
        &[spec],
        false,
        false,
        false,
        None,
        None,
        None,
        None,
        None,
        false,
        false,
        false,
        false,
        false,
        false,
        false,
        None,
        None,
        None,
        false,
    )
    .await;

    // The terminal closes the moment this returns, so hold the outcome. Failing
    // to wait must not stand in for what actually went wrong.
    match result {
        Err(err) => {
            info!("{err}");
            let _ = wait_for_close();
            Err(err)
        }
        Ok(()) => wait_for_close(),
    }
}

fn wait_for_close() -> SoarResult<()> {
    // Nothing is decided here, so a closed stdin is as good as Enter.
    interactive_ask("\nPress Enter to close: ").ok();
    Ok(())
}

#[cfg(test)]
#[path = "url_handler_tests.rs"]
mod tests;
