//! Registers the program in the browsers, exports the extension, removes both, and checks what is missing.

mod browsers;
mod doctor;
pub mod extension;
mod install;

pub use browsers::browser_names;
pub use doctor::{doctor, is_healthy, Check, NEW_ID_STEP};
pub use install::{install, uninstall, File, SetupError};

use std::path::PathBuf;

/// Says where things are on this computer.
#[derive(Clone, Debug)]
pub struct Paths {
    /// The name of the system: `darwin`, `linux` or another one, which is not supported.
    pub os: String,
    /// The folder for application settings.
    pub config_dir: PathBuf,
    /// This program.
    pub binary: PathBuf,
    /// The folder of the sockets.
    pub socket_dir: PathBuf,
    /// The files of the extension inside this program, by name.
    pub extension: extension::Files,
}

impl Paths {
    /// The folder that the person loads into the browser.
    pub fn extension_dir(&self) -> PathBuf {
        self.config_dir.join("marshal").join("extension")
    }
}
