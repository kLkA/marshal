use crate::browsers::{browser_names, choose, Browser, BROWSERS};
use crate::extension::{self, make_dir, remove_file, write_file, HOST_NAME, ID, ORIGIN_PREFIX};
use crate::Paths;
use marshal_protocol::json::{self, Members, Value};
use marshal_protocol::text::{os_error, quote};
use marshal_protocol::{lock, SOCKET_SUFFIX};
use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

/// A file or a folder that install or uninstall touches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    /// `write`, `remove` or `keep`.
    pub action: &'static str,
    pub path: String,
    pub note: String,
}

impl File {
    fn new(action: &'static str, path: &Path, note: impl Into<String>) -> Self {
        File { action, path: path.display().to_string(), note: note.into() }
    }
}

/// Why nothing was installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetupError {
    /// The name is not in the table.
    UnknownBrowser(String),
    /// A browser starts another marshal program that exists.
    OtherProgram {
        path: String,
        binary: String,
    },
    Other(String),
}

impl fmt::Display for SetupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SetupError::UnknownBrowser(name) => {
                write!(f, "unknown browser {}, use one of: {}", quote(name), browser_names().join(", "))
            }
            SetupError::OtherProgram { path, binary } => {
                write!(f, "{path} belongs to another program: {binary}; nothing was written, use --force to replace it")
            }
            SetupError::Other(message) => f.write_str(message),
        }
    }
}

impl From<String> for SetupError {
    fn from(message: String) -> Self {
        SetupError::Other(message)
    }
}

fn manifest_for(binary: &Path) -> String {
    let origins = [format!("{ORIGIN_PREFIX}{ID}/")];
    Members::new()
        .with("name", HOST_NAME)
        .with("description", "marshal native messaging host")
        .with("path", &binary.display().to_string())
        .with("type", "stdio")
        .with("allowed_origins", json::list(&origins, |origin| Value::from(origin)))
        .done()
        .to_file()
}

/// Returns the program that a manifest names, or an empty text when there is no valid manifest.
pub(crate) fn registered(path: &Path) -> Result<String, String> {
    match fs::read(path) {
        Ok(content) => {
            let manifest = json::parse(&String::from_utf8_lossy(&content));
            Ok(manifest.and_then(|manifest| manifest.text("path")).unwrap_or_default())
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        Err(error) => Err(os_error("open", &path.display().to_string(), &error)),
    }
}

impl Paths {
    /// Reports whether a manifest names an existing program that is not this one.
    pub(crate) fn belongs_to_other(&self, binary: &str) -> bool {
        let file = |path: &Path| fs::metadata(path).ok().map(|info| (info.dev(), info.ino()));
        file(Path::new(binary)).is_some_and(|other| file(&self.binary) != Some(other))
    }
}

/// Exports the extension and registers the program in the named browsers, or in all that are in use. Without `force` it
/// writes nothing when one of them starts another program.
pub fn install(paths: &Paths, names: &[String], force: bool, dry_run: bool) -> Result<Vec<File>, SetupError> {
    let manifests = manifests_of(paths, &choose(paths, names)?);
    let mut files = vec![File::new("write", &paths.extension_dir(), "")];
    for path in &manifests {
        let old = registered(path)?;
        if paths.belongs_to_other(&old) && !force {
            return Err(SetupError::OtherProgram { path: path.display().to_string(), binary: old });
        }
        let is_new = old.is_empty() || Path::new(&old) == paths.binary;
        files.push(File::new("write", path, if is_new { String::new() } else { format!("replaces {old}") }));
    }
    if dry_run {
        return Ok(files);
    }
    extension::export(paths.extension, &paths.extension_dir())?;
    let content = manifest_for(&paths.binary);
    for path in &manifests {
        if let Some(dir) = path.parent() {
            make_dir(dir)?;
        }
        write_file(path, content.as_bytes())?;
    }
    Ok(files)
}

/// Lists each path once: Brave and Chrome share a folder.
fn manifests_of(paths: &Paths, chosen: &[&Browser]) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for path in chosen.iter().flat_map(|browser| browser.manifests(paths)) {
        if !found.contains(&path) {
            found.push(path);
        }
    }
    found
}

/// Removes what [`install`] and the host wrote. A manifest that names another program that still exists stays, and then
/// the extension and the sockets stay too: they belong to that program.
pub fn uninstall(paths: &Paths, dry_run: bool) -> Result<Vec<File>, SetupError> {
    let mut files = Vec::new();
    let mut shared = false;
    for path in manifests_of(paths, &BROWSERS.iter().collect::<Vec<_>>()) {
        let binary = registered(&path)?;
        if fs::symlink_metadata(&path).is_err() {
            continue;
        }
        if paths.belongs_to_other(&binary) {
            files.push(File::new("keep", &path, format!("belongs to {binary}")));
            shared = true;
            continue;
        }
        files.push(File::new("remove", &path, ""));
        if !dry_run {
            remove_file(&path)?;
        }
    }
    if shared {
        return Ok(files);
    }
    let extension_dir = paths.extension_dir();
    if extension_dir.exists() {
        files.push(File::new("remove", &extension_dir, ""));
        if !dry_run {
            extension::remove(paths.extension, &extension_dir)?;
        }
    }
    remove_sockets(paths, &mut files, dry_run)?;
    Ok(files)
}

/// Deletes the sockets and locks of hosts that have ended, and the folder when it is empty. The files of a running host
/// stay: without them no command could reach the browser.
fn remove_sockets(paths: &Paths, files: &mut Vec<File>, dry_run: bool) -> Result<(), String> {
    let dir = &paths.socket_dir;
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(os_error("open", &dir.display().to_string(), &error)),
    };
    let sockets: BTreeSet<String> = entries
        .flatten()
        .map(|entry| entry.path().display().to_string())
        .map(|path| path.strip_suffix(lock::SUFFIX).map(str::to_string).unwrap_or(path))
        .filter(|path| path.ends_with(SOCKET_SUFFIX))
        .collect();
    let mut running = false;
    for socket in sockets {
        if !remove_socket(&socket, dry_run)? {
            running = true;
            let note = "its browser is running; remove the extension there, then run uninstall again";
            files.push(File::new("keep", Path::new(&socket), note));
        }
    }
    if running {
        return Ok(());
    }
    files.push(File::new("remove", dir, ""));
    if !dry_run {
        // Both folders go only when they are empty.
        let _ = fs::remove_dir(dir);
        let _ = dir.parent().map(fs::remove_dir);
    }
    Ok(())
}

/// Returns false when a running host holds the lock.
fn remove_socket(socket: &str, dry_run: bool) -> Result<bool, String> {
    let lock_file = format!("{socket}{}", lock::SUFFIX);
    if dry_run && !Path::new(&lock_file).exists() {
        return Ok(true);
    }
    let Some(_held) = lock::try_lock(socket)? else {
        return Ok(false);
    };
    if !dry_run {
        remove_file(Path::new(socket))?;
        remove_file(Path::new(&lock_file))?;
    }
    Ok(true)
}
