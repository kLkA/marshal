//! The files of the browser extension on the disk.

use marshal_protocol::text::os_error;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::Path;
use std::process;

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

/// Writes a file in one step: the browser sees the old content or the new one, and never a part. The new content waits in a
/// file beside it, because a rename inside one folder is a single step.
pub(crate) fn write_file(path: &Path, content: &[u8]) -> Result<(), String> {
    // A link stays a link, and the file behind it gets the content.
    let target = path.canonicalize().unwrap_or_else(|_| path.into());
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    let waiting = target.with_file_name(format!(".{name}.{}.new", process::id()));
    let file = OpenOptions::new().write(true).create(true).truncate(true).mode(0o644).open(&waiting);
    let written = file.and_then(|mut file| {
        file.write_all(content)?;
        file.sync_all()
    });
    written.and_then(|()| fs::rename(&waiting, &target)).map_err(|error| {
        let _ = fs::remove_file(&waiting);
        os_error("open", &path.display().to_string(), &error)
    })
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

#[cfg(test)]
mod tests {
    use super::*;
    use marshal_testing::TempDir;
    use std::os::unix::fs::{symlink, MetadataExt};
    use std::thread;

    fn names(dir: &Path) -> Vec<String> {
        let entries = fs::read_dir(dir).unwrap().flatten();
        let mut names: Vec<_> = entries.map(|entry| entry.file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }

    #[test]
    fn a_reader_never_sees_a_part_of_a_file() {
        let dir = TempDir::new();
        let path = dir.path().join("background.js");
        let contents = [vec![b'a'; 1 << 20], vec![b'b'; 1 << 20]];
        write_file(&path, &contents[0]).unwrap();
        thread::scope(|scope| {
            let writer = scope.spawn(|| (0..40).for_each(|round| write_file(&path, &contents[round % 2]).unwrap()));
            while !writer.is_finished() {
                let found = fs::read(&path).unwrap();
                assert!(contents.contains(&found), "{} bytes, or a mix", found.len());
            }
        });
        assert_eq!(names(dir.path()), ["background.js"]);
        assert_eq!(fs::metadata(&path).unwrap().mode() & 0o7133, 0, "the file is for everybody to read");
    }

    #[test]
    fn a_failed_write_leaves_the_folder_as_it_was() {
        let dir = TempDir::new();
        let taken = dir.path().join("taken");
        fs::create_dir(&taken).unwrap();
        assert!(write_file(&taken, b"new").is_err());
        assert!(write_file(&dir.path().join("absent/file"), b"new").is_err());
        assert_eq!(names(dir.path()), ["taken"]);
    }

    #[test]
    fn a_link_stays_a_link() {
        let dir = TempDir::new();
        let file = dir.write("own/manifest.json", "old");
        let link = dir.path().join("manifest.json");
        symlink(&file, &link).unwrap();
        write_file(&link, b"new").unwrap();
        assert!(link.is_symlink());
        assert_eq!(fs::read_to_string(&file).unwrap(), "new");
    }
}
