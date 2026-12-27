//! The lock file of a running host. The system frees the lock when the process ends, also after a crash.

use crate::text::os_error;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};

/// Makes the name of the lock file from the path of the socket.
pub const SUFFIX: &str = ".lock";
const FILE_MODE: u32 = 0o600;

/// Takes the lock of a socket. `None` means that another process holds it. Dropping the file frees the lock.
pub fn try_lock(socket: &str) -> Result<Option<File>, String> {
    let path = format!("{socket}{SUFFIX}");
    loop {
        let mut options = OpenOptions::new();
        options.create(true).truncate(false).read(true).write(true).mode(FILE_MODE);
        let file = options.open(&path).map_err(|error| os_error("open", &path, &error))?;
        if let Err(error) = flock(&file) {
            if error.kind() == io::ErrorKind::WouldBlock {
                return Ok(None);
            }
            return Err(os_error("lock", &path, &error));
        }
        // Between open and lock another process can remove the file. A lock on it would then protect nothing.
        let opened = file.metadata().map_err(|error| os_error("stat", &path, &error))?;
        let same = |current: fs::Metadata| (current.dev(), current.ino()) == (opened.dev(), opened.ino());
        if fs::metadata(&path).is_ok_and(same) {
            return Ok(Some(file));
        }
    }
}

fn flock(file: &File) -> io::Result<()> {
    loop {
        // SAFETY: the descriptor belongs to `file`, which is open during the call.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}
