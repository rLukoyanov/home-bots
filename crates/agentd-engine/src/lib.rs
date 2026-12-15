//! Drives the `opencode` CLI through its ACP server.

pub mod acp;
pub mod env;

pub use acp::{choose_option, Client, Event, PermissionOption, PermissionReply};
