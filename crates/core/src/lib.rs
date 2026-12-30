//! Shared by the `brain` command (service + agent connection) and the desktop app.
#[cfg(feature = "ai")]
pub mod ai;
pub mod db;
pub mod import;
pub mod index;
pub mod paths;
pub mod project;
pub mod redact;
pub mod search;
pub mod storage;
pub mod vault;

pub use anyhow::{Context, Result, anyhow, bail};
pub use paths::{Area, Home};
pub use rusqlite::Connection;
