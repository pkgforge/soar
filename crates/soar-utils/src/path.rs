use std::{
    env,
    path::{Component, Path, PathBuf},
};

use nix::unistd::Uid;

use crate::{
    error::{PathError, PathResult},
    system::get_username,
};

/// Returns `true` if `name` is a single, normal path component that is safe to
/// join onto a directory.
///
/// Rejects empty strings, absolute paths, `.`/`..`, and any value containing a
/// path separator. Use this for untrusted values that become a path component,
/// such as repository names or package `provides` entries, where a join must
/// not escape its base directory.
///
/// # Example
///
/// ```
/// use soar_utils::path::is_safe_component;
///
/// assert!(is_safe_component("soarpkgs"));
/// assert!(!is_safe_component("../etc"));
/// ```
pub fn is_safe_component(name: &str) -> bool {
    let mut components = Path::new(name).components();
    !name.contains(['/', '\0'])
        && matches!(components.next(), Some(Component::Normal(_)))
        && components.next().is_none()
}

/// Whether `a` and `b` name the same file or directory, also when one of
/// them reaches it through a symlink.
pub fn is_same_path(a: &Path, b: &Path) -> bool {
    a == b
        || matches!(
            (std::fs::canonicalize(a), std::fs::canonicalize(b)),
            (Ok(a), Ok(b)) if a == b
        )
}

/// Resolves a path string that may contain environment variables
///
/// This method expands environment variables in the format `$VAR` or `${VAR}`, resolves tilde
/// (`~`) to the user's home directory when it appears at the start of the path, and converts
/// relative paths to absolute paths based on the current working directory.
///
/// # Arguments
///
/// * `path` - The path string that may contain environment variables and tilde expansion
///
/// # Returns
///
/// Returns an absolute [`PathBuf`] with all variables expanded, or a [`PathError`] if the path
/// is invalid or variables cannot be resolved.
///
/// # Errors
///
/// * [`PathError::Empty`] if the path is empty
/// * [`PathError::FailedToGetCurrentDir`] if the current directory cannot be determined
/// * [`PathError::MissingEnvVar`] if the environment variables are undefined
///
/// # Example
///
/// ```
/// use soar_utils::error::PathResult;
/// use soar_utils::path::resolve_path;
///
/// fn main() -> PathResult<()> {
///     let resolved = resolve_path("$HOME/path/to/file")?;
///     println!("Resolved path is {:#?}", resolved);
///     Ok(())
/// }
/// ```
pub fn resolve_path(path: &str) -> PathResult<PathBuf> {
    resolve_path_with(path, |var| var.to_string())
}

/// Resolves a path, mapping every environment variable name through `rename`
/// before it is looked up.
///
/// Callers that own a namespaced set of variables use this to redirect the
/// references a path contains without rewriting the path itself.
pub fn resolve_path_with(path: &str, rename: impl Fn(&str) -> String) -> PathResult<PathBuf> {
    resolve_path_exact_with(path.trim(), rename)
}

/// Like [`resolve_path_with`], but keeps all whitespace in a filename.
pub fn resolve_path_exact_with(path: &str, rename: impl Fn(&str) -> String) -> PathResult<PathBuf> {
    resolve_with(path, rename, false)
}

/// Like [`resolve_path_with`], but rejects any variable or leading tilde that
/// expands to an empty string. Use this where dropping a path component
/// would grant access to a broader directory.
pub fn resolve_path_with_nonempty_vars(
    path: &str,
    rename: impl Fn(&str) -> String,
) -> PathResult<PathBuf> {
    resolve_with(path, rename, true)
}

fn resolve_with(
    path: &str,
    rename: impl Fn(&str) -> String,
    reject_empty: bool,
) -> PathResult<PathBuf> {
    if path.is_empty() || (reject_empty && path.trim().is_empty()) {
        return Err(PathError::Empty);
    }

    let resolved = expand_variables(path, &rename, reject_empty)?;
    let path_buf = PathBuf::from(resolved);

    if path_buf.is_absolute() {
        Ok(path_buf)
    } else {
        env::current_dir()
            .map(|cwd| cwd.join(path_buf))
            .map_err(|err| {
                PathError::FailedToGetCurrentDir {
                    source: err,
                }
            })
    }
}

/// Returns the user's home directory
///
/// This method first checks the `HOME` environment variables. If not set, it falls back to
/// constructing the path `/home/{username}` where username is obtained from the system.
///
/// # Example
///
/// ```
/// use soar_utils::path::home_dir;
///
/// let home = home_dir();
/// println!("Home dir is {:#?}", home);
/// ```
pub fn home_dir() -> PathBuf {
    env::var("HOME").map(PathBuf::from).unwrap_or_else(|_| {
        let user = get_username().unwrap_or_else(|| Uid::current().to_string());
        PathBuf::from(format!("/home/{user}"))
    })
}

/// Returns the user's config directory following XDG Base Directory Specification
///
/// This method checks the `XDG_CONFIG_HOME` environment variable. If not set, it defaults to
/// `$HOME/.config`
///
/// # Example
///
/// ```
/// use soar_utils::path::xdg_config_home;
///
/// let config = xdg_config_home();
/// println!("Config dir is {:#?}", config);
/// ```
pub fn xdg_config_home() -> PathBuf {
    env::var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| home_dir().join(".config"))
}

/// Returns the user's data directory following XDG Base Directory Specification
///
/// This method checks the `XDG_DATA_HOME` environment variable. If not set, it defaults to
/// `$HOME/.local/share`
///
/// # Example
///
/// ```
/// use soar_utils::path::xdg_data_home;
///
/// let data = xdg_data_home();
/// println!("Data dir is {:#?}", data);
/// ```
pub fn xdg_data_home() -> PathBuf {
    env::var("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| home_dir().join(".local/share"))
}

/// Returns the user's cache directory following XDG Base Directory Specification
///
/// This method checks the `XDG_CACHE_HOME` environment variable. If not set, it defaults to
/// `$HOME/.cache`
///
/// # Example
///
/// ```
/// use soar_utils::path::xdg_cache_home;
///
/// let cache = xdg_cache_home();
/// println!("Cache dir is {:#?}", cache);
/// ```
pub fn xdg_cache_home() -> PathBuf {
    env::var("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| home_dir().join(".cache"))
}

/// Returns the desktop directory
pub fn desktop_dir(system: bool) -> PathBuf {
    if system {
        PathBuf::from("/usr/local/share/applications")
    } else {
        xdg_data_home().join("applications")
    }
}

/// Returns the icons directory
pub fn icons_dir(system: bool) -> PathBuf {
    if system {
        PathBuf::from("/usr/local/share/icons/hicolor")
    } else {
        xdg_data_home().join("icons/hicolor")
    }
}

fn expand_variables(
    path: &str,
    rename: &impl Fn(&str) -> String,
    reject_empty: bool,
) -> PathResult<String> {
    let mut result = String::with_capacity(path.len());
    let mut chars = path.chars().peekable();

    while let Some(c) = chars.next() {
        let before = result.len();
        match c {
            '$' => {
                if chars.peek() == Some(&'{') {
                    chars.next();
                    let var_name = consume_until(&mut chars, '}')?;
                    expand_env_var(&var_name, &mut result, path, rename)?;
                } else {
                    let var_name = consume_var_name(&mut chars);
                    if var_name.is_empty() {
                        result.push('$');
                    } else {
                        expand_env_var(&var_name, &mut result, path, rename)?;
                    }
                }
            }
            '~' if result.is_empty() => result.push_str(&home_dir().to_string_lossy()),
            _ => result.push(c),
        }
        if reject_empty && result.len() == before {
            return Err(PathError::Empty);
        }
    }

    Ok(result)
}

fn consume_until(
    chars: &mut std::iter::Peekable<std::str::Chars>,
    delimiter: char,
) -> PathResult<String> {
    let mut var_name = String::new();

    for c in chars.by_ref() {
        if c == delimiter {
            return Ok(var_name);
        }
        var_name.push(c);
    }

    Err(PathError::UnclosedVariable {
        input: format!("${{{var_name}"),
    })
}

fn consume_var_name(chars: &mut std::iter::Peekable<std::str::Chars>) -> String {
    let mut var_name = String::new();

    while let Some(&c) = chars.peek() {
        if c.is_alphanumeric() || c == '_' {
            var_name.push(chars.next().unwrap());
        } else {
            break;
        }
    }

    var_name
}

fn expand_env_var(
    var_name: &str,
    result: &mut String,
    original: &str,
    rename: &impl Fn(&str) -> String,
) -> PathResult<()> {
    let var_name = rename(var_name);
    match var_name.as_str() {
        "HOME" => result.push_str(&home_dir().to_string_lossy()),
        "XDG_CONFIG_HOME" => result.push_str(&xdg_config_home().to_string_lossy()),
        "XDG_DATA_HOME" => result.push_str(&xdg_data_home().to_string_lossy()),
        "XDG_CACHE_HOME" => result.push_str(&xdg_cache_home().to_string_lossy()),
        _ => {
            let value = env::var(&var_name).map_err(|_| {
                PathError::MissingEnvVar {
                    input: original.into(),
                    var: var_name.clone(),
                }
            })?;
            result.push_str(&value);
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "path_tests.rs"]
mod tests;
