/// Serializes the tests that mutate the process environment.
#[cfg(test)]
static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
pub fn with_env<F>(vars: Vec<(&str, &str)>, f: F)
where
    F: FnOnce(),
{
    let _guard = ENV_LOCK.lock().unwrap_or_else(|err| err.into_inner());

    let old_vars: Vec<_> = vars
        .iter()
        .map(|(k, _)| (*k, std::env::var(k).ok()))
        .collect();

    for (key, value) in &vars {
        // SAFETY: test-only, and serialized with the other tests that change the
        // environment by `ENV_LOCK`.
        unsafe { std::env::set_var(key, value) };
    }

    f();

    for (key, old_value) in old_vars {
        match old_value {
            Some(v) => unsafe { std::env::set_var(key, v) },
            None => unsafe { std::env::remove_var(key) },
        }
    }
}

/// Runs `f` with soar's files in a temporary configuration directory, which
/// it is given, and `CONFIG_PATH` naming `soar.stav` in it. The data
/// directory is temporary too, so the interfaces soar installs stay inside.
#[cfg(test)]
pub fn in_config_dir(f: impl FnOnce(&std::path::Path)) {
    use crate::{config::CONFIG_PATH, entry::FILE_NAME};

    let home = tempfile::TempDir::new().unwrap();
    let dir = home.path().join("soar");
    let data = home.path().join("data");
    std::fs::create_dir_all(&dir).unwrap();
    with_env(
        vec![
            ("XDG_CONFIG_HOME", home.path().to_str().unwrap()),
            ("XDG_DATA_HOME", data.to_str().unwrap()),
        ],
        || {
            let previous =
                std::mem::replace(&mut *CONFIG_PATH.write().unwrap(), dir.join(FILE_NAME));
            f(&dir);
            *CONFIG_PATH.write().unwrap() = previous;
        },
    );
}

/// Sets an environment variable until it is dropped. Only for use inside
/// [`with_env`] or [`in_config_dir`], which hold the environment lock.
#[cfg(test)]
pub struct EnvVar(&'static str);

#[cfg(test)]
impl EnvVar {
    pub fn set(key: &'static str, value: impl AsRef<std::ffi::OsStr>) -> Self {
        // SAFETY: test-only, and the caller holds `ENV_LOCK`.
        unsafe { std::env::set_var(key, value) };
        Self(key)
    }
}

#[cfg(test)]
impl Drop for EnvVar {
    fn drop(&mut self) {
        // SAFETY: as in `EnvVar::set`.
        unsafe { std::env::remove_var(self.0) };
    }
}
