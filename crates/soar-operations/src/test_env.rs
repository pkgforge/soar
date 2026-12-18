//! The process-wide state that tests change, and the turns they take.

use std::{
    path::Path,
    sync::{Mutex, MutexGuard},
};

/// Repository paths are read from the global configuration, and the stav
/// interfaces from the environment, so the tests that set them take turns.
pub static GLOBAL_CONFIG: Mutex<()> = Mutex::new(());

/// Takes the turn and points `XDG_DATA_HOME` at `dir`. Loading the metadata
/// writes the stav interfaces there, and not into the user's data directory.
pub fn data_home(dir: &Path) -> MutexGuard<'static, ()> {
    let turn = GLOBAL_CONFIG.lock().unwrap_or_else(|e| e.into_inner());
    // SAFETY: test-only, and changed only by the holder of the turn.
    unsafe { std::env::set_var("XDG_DATA_HOME", dir) };
    turn
}
