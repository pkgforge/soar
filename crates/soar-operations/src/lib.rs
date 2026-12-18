pub mod context;
pub mod progress;
pub mod types;
pub mod utils;

pub mod apply;
pub mod health;
pub mod install;
pub mod list;
mod recipe;
pub mod remove;
pub mod repo;
pub mod run;
pub mod search;
pub mod switch;
pub mod sync;
pub mod update;

#[cfg(test)]
mod test_env;
#[cfg(test)]
mod test_http;

pub use context::SoarContext;
pub use types::*;
