//! The files of the browser extension on the disk.

use marshal_protocol::text::os_error;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::Path;

/// Comes from the public key in the manifest, so it is the same on every computer.
pub const ID: &str = "nlnpomfbfilnajimlcfmnleanckhfnfc";
/// The name under which the extension asks the browser for the program.
pub const HOST_NAME: &str = "io.github.klka.marshal";
/// Together with [`ID`] this is the origin that the browser gives to the program as its first argument.
pub const ORIGIN_PREFIX: &str = "chrome-extension://";

/// Names and contents.
pub type Files = &'static [(&'static str, &'static [u8])];

/// Writes the files into the folder. It leaves other files alone.
pub fn export(files: Files, dir: &Path) -> Result<(), String> {
    make_dir(dir)?;
    files.iter().try_for_each(|(name, content)| write_file(&dir.join(name), content))
}

/// Reports whether the folder holds the files of this program.
pub fn is_current(files: Files, dir: &Path) -> Result<bool, String> {
    let mut current = true;
    for (name, content) in files {
        let path = dir.join(name);
        match fs::read(&path) {
            Ok(found) => current &= found == *content,
            Err(error) if error.kind() == io::ErrorKind::NotFound => current = false,
            Err(error) => return Err(os_error("open", &path.display().to_string(), &error)),
        }
    }
    Ok(current)
}

/// Deletes the files of the extension from the folder, and the folder when nothing else is in it.
pub fn remove(files: Files, dir: &Path) -> Result<(), String> {
    files.iter().try_for_each(|(name, _)| remove_file(&dir.join(name)))?;
    let _ = fs::remove_dir(dir);
    Ok(())
}

pub(crate) fn make_dir(dir: &Path) -> Result<(), String> {
    let made = DirBuilder::new().recursive(true).mode(0o755).create(dir);
    made.map_err(|error| os_error("mkdir", &dir.display().to_string(), &error))
}

pub(crate) fn write_file(path: &Path, content: &[u8]) -> Result<(), String> {
    let file = OpenOptions::new().write(true).create(true).truncate(true).mode(0o644).open(path);
    let written = file.and_then(|mut file| file.write_all(content));
    written.map_err(|error| os_error("open", &path.display().to_string(), &error))
}

/// Deletes a file. A missing one is no error.
pub(crate) fn remove_file(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            Err(os_error("remove", &path.display().to_string(), &error))
        }
        _ => Ok(()),
    }
}
