use std::env;

use nix::unistd::{User, geteuid};

/// Retrieves the platform string in the format `ARCH-OS`.
///
/// This function combines the architecture (e.g., `x86_64`) and the operating
/// system (e.g., `linux`) into a single string to identify the platform.
pub fn platform() -> String {
    format!("{}-{}", std::env::consts::ARCH, std::env::consts::OS)
}

trait UsernameSource {
    fn env_var(&self, key: &str) -> Option<String>;
    fn uid_name(&self) -> Option<String>;
}

struct SystemSource;

impl UsernameSource for SystemSource {
    fn env_var(&self, key: &str) -> Option<String> {
        env::var(key).ok()
    }

    fn uid_name(&self) -> Option<String> {
        User::from_uid(geteuid())
            .ok()
            .and_then(|u| u.map(|u| u.name))
    }
}

fn get_username_with<S: UsernameSource>(src: &S) -> Option<String> {
    // The uid answers for the process; the environment answers for whoever
    // set it. Empty values select nothing.
    let non_empty = |key: &str| src.env_var(key).filter(|s| !s.is_empty());
    src.uid_name()
        .filter(|s| !s.is_empty())
        .or_else(|| non_empty("USER"))
        .or_else(|| non_empty("LOGNAME"))
}

/// Returns the username of the current user, if it can be determined.
///
/// Prefers the effective uid over `USER`/`LOGNAME`, which anyone can set.
pub fn get_username() -> Option<String> {
    get_username_with(&SystemSource)
}

/// Whether this process runs with an effective uid of root.
pub fn is_root() -> bool {
    geteuid().is_root()
}

#[cfg(test)]
#[path = "system_tests.rs"]
mod tests;
