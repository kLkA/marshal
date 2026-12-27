//! The messages between the command, the host and the extension, and the unix sockets that carry them.
//!
//! Programs use the crate `marshal-client`, which gives all of this again together with the client.

mod error;
pub mod json;
pub mod lock;
mod messages;
mod sockets;
mod tables;
pub mod text;

pub use error::{Error, Part, Profile, StepError};
pub use messages::*;
pub use sockets::{
    clean_path, config_dir, home_dir, read_line, write_all, LineError, Sockets, Transport, SOCKET_SUFFIX,
};
