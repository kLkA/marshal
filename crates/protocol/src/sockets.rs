use crate::text::{os_error, quote, reason};
use crate::{Error, Request, Response, MAX_REQUEST};
use std::env;
use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::fs::{FileTypeExt, MetadataExt};
use std::os::unix::net::UnixStream;
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

const OWN_DIR: &str = "marshal";
const SOCKET_DIR: &str = "run";
/// Ends the name of each socket. The profile id stands before it.
pub const SOCKET_SUFFIX: &str = ".sock";
const OTHERS_ACCESS: u32 = 0o077;
const MAX_ANSWER: usize = 64 << 20;
/// The size of `sun_path` without the zero at the end.
const MAX_SOCKET_PATH: usize = if cfg!(target_os = "linux") { 107 } else { 103 };
/// Has the length of the ids that the extension makes.
const ANY_ID: &str = "0123456789abcdef";

/// Carries requests to the browser profiles that run on this computer. An own transport must answer `hello` with a
/// [`Hello`](crate::Hello) whose two protocol versions are [`VERSION`](crate::VERSION), `state` with a
/// [`State`](crate::State) and `apply` with an [`Outcome`](crate::Outcome). A failure is a [`Response`] with a code,
/// or an error when nothing was reached.
pub trait Transport: Sync {
    /// Lists the profiles that may be running. The form of an address belongs to the transport.
    fn addresses(&self) -> Result<Vec<String>, Error>;

    /// Sends one request to the profile at the address and returns its answer. The error is
    /// [`Error::NotConnected`] when nothing serves this address, and [`Error::TimedOut`] when the answer did not come
    /// before the deadline.
    fn call(&self, address: &str, request: &Request, deadline: Instant) -> Result<Response, Error>;
}

/// The transport of the native messaging host: one unix socket for each running profile.
#[derive(Clone, Debug)]
pub struct Sockets {
    /// The folder of the sockets. Only its owner may have access to it.
    pub dir: PathBuf,
}

impl Sockets {
    /// Returns the transport with the folder that the host uses.
    pub fn of_this_user() -> Result<Self, Error> {
        let config = config_dir().map_err(Error::Other)?;
        Ok(Sockets { dir: config.join(OWN_DIR).join(SOCKET_DIR) })
    }

    /// The socket of the profile with this id. The system limits the length of such a path.
    pub fn socket_path(&self, id: &str) -> Result<String, Error> {
        let path = self.dir.join(format!("{id}{SOCKET_SUFFIX}")).display().to_string();
        let length = path.len();
        if length > MAX_SOCKET_PATH {
            return Err(Error::Other(format!(
                "the path of the socket has {length} bytes, this system allows {MAX_SOCKET_PATH}: {path}; marshal needs a home folder with a shorter path"
            )));
        }
        Ok(path)
    }
}

impl Transport for Sockets {
    /// Returns the paths of the sockets in the folder. A folder that does not exist has none.
    fn addresses(&self) -> Result<Vec<String>, Error> {
        self.socket_path(ANY_ID)?;
        let dir = self.dir.display().to_string();
        let info = match fs::symlink_metadata(&self.dir) {
            Ok(info) => info,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(Error::Other(os_error("lstat", &dir, &error))),
        };
        if !info.is_dir() || info.mode() & OTHERS_ACCESS != 0 {
            let (mode, quoted) = (mode_text(&info), quote(&dir));
            return Err(Error::Other(format!(
                "{dir} must be a folder that only you can open, its mode is {mode}; run: chmod 700 {quoted}"
            )));
        }
        let entries = fs::read_dir(&self.dir);
        let entries = entries.map_err(|error| Error::Other(os_error("open", &dir, &error)))?;
        let mut paths: Vec<String> = entries
            .flatten()
            .map(|entry| entry.path().display().to_string())
            .filter(|path| path.ends_with(SOCKET_SUFFIX))
            .collect();
        paths.sort();
        Ok(paths)
    }

    /// Opens a connection for the request, writes it as one line of JSON and reads one line.
    fn call(&self, address: &str, request: &Request, deadline: Instant) -> Result<Response, Error> {
        let mut payload = request.to_message();
        if payload.len() > MAX_REQUEST {
            return Err(Error::TooLarge);
        }
        payload.push('\n');
        let mut stream = connect(address, deadline)?;
        let line = write_all(&mut stream, payload.as_bytes(), deadline)
            .and_then(|()| read_line(&mut stream, MAX_ANSWER, deadline))
            .map_err(|error| match error {
                LineError::TimedOut => Error::TimedOut,
                LineError::Ended(_) => Error::NotConnected("the browser closed the connection".into()),
                LineError::Failed(message) => Error::Other(message),
            })?;
        Response::from_message(&String::from_utf8_lossy(&line))
            .map_err(|error| Error::Other(format!("the answer of the browser is not valid: {error}")))
    }
}

/// Connects in a thread of its own: on Linux the call waits when the queue of the socket is full, and it takes no time
/// limit.
fn connect(address: &str, deadline: Instant) -> Result<UnixStream, Error> {
    let (sender, receiver) = mpsc::channel();
    let path = address.to_string();
    thread::spawn(move || sender.send(UnixStream::connect(path)));
    match receiver.recv_timeout(left(deadline)) {
        Ok(Ok(stream)) => Ok(stream),
        Ok(Err(error)) => Err(Error::NotConnected(format!("dial unix {address}: connect: {}", reason(&error)))),
        Err(_) => Err(Error::TimedOut),
    }
}

fn left(deadline: Instant) -> Duration {
    deadline.saturating_duration_since(Instant::now())
}

/// Why a line did not come or go as a whole.
#[derive(Debug)]
pub enum LineError {
    TimedOut,
    /// The other side closed the connection, or the limit was reached. It has the number of bytes before.
    Ended(usize),
    Failed(String),
}

impl From<io::Error> for LineError {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => LineError::TimedOut,
            io::ErrorKind::BrokenPipe | io::ErrorKind::ConnectionReset => LineError::Ended(0),
            _ => LineError::Failed(reason(&error)),
        }
    }
}

/// Reads up to the end of a line, which it leaves out, and at most `limit` bytes.
pub fn read_line(stream: &mut UnixStream, limit: usize, deadline: Instant) -> Result<Vec<u8>, LineError> {
    let mut line = Vec::new();
    let mut part = [0; 16 << 10];
    while line.len() < limit {
        let rest = left(deadline);
        if rest.is_zero() {
            return Err(LineError::TimedOut);
        }
        // macOS refuses the option when the other side has closed the connection. A read does not wait then.
        let _ = stream.set_read_timeout(Some(rest));
        let most = part.len().min(limit - line.len());
        let count = match stream.read(&mut part[..most]) {
            Ok(count) => count,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error.into()),
        };
        if count == 0 {
            break;
        }
        if let Some(end) = part[..count].iter().position(|byte| *byte == b'\n') {
            line.extend_from_slice(&part[..end]);
            return Ok(line);
        }
        line.extend_from_slice(&part[..count]);
    }
    Err(LineError::Ended(line.len()))
}

/// Writes everything before the deadline.
pub fn write_all(stream: &mut UnixStream, mut payload: &[u8], deadline: Instant) -> Result<(), LineError> {
    while !payload.is_empty() {
        let rest = left(deadline);
        if rest.is_zero() {
            return Err(LineError::TimedOut);
        }
        let _ = stream.set_write_timeout(Some(rest));
        match stream.write(payload) {
            Ok(count) => payload = &payload[count..],
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(())
}

/// The mode with a letter for the kind of the file and one for each permission.
fn mode_text(info: &fs::Metadata) -> String {
    let kind = info.file_type();
    let mode = info.mode();
    let kinds = [
        ('d', kind.is_dir()),
        ('L', kind.is_symlink()),
        ('p', kind.is_fifo()),
        ('S', kind.is_socket()),
        ('u', mode & 0o4000 != 0),
        ('g', mode & 0o2000 != 0),
        ('t', mode & 0o1000 != 0),
    ];
    let mut text: String = kinds.iter().filter(|(_, given)| *given).map(|(letter, _)| *letter).collect();
    if text.is_empty() {
        text.push('-');
    }
    for (position, letter) in "rwxrwxrwx".chars().enumerate() {
        text.push(if mode & (0o400 >> position) != 0 { letter } else { '-' });
    }
    text
}

/// The home folder of the person.
pub fn home_dir() -> Result<PathBuf, String> {
    variable("HOME").map(|home| clean_path(&home)).ok_or_else(|| "$HOME is not defined".into())
}

/// The folder for the settings of programs.
pub fn config_dir() -> Result<PathBuf, String> {
    if cfg!(target_os = "macos") {
        return Ok(home_dir()?.join("Library/Application Support"));
    }
    match (variable("XDG_CONFIG_HOME"), variable("HOME")) {
        (Some(dir), _) if Path::new(&dir).is_relative() => Err("path in $XDG_CONFIG_HOME is relative".into()),
        (Some(dir), _) => Ok(clean_path(&dir)),
        (None, Some(home)) => Ok(clean_path(&home).join(".config")),
        (None, None) => Err("neither $XDG_CONFIG_HOME nor $HOME are defined".into()),
    }
}

fn variable(name: &str) -> Option<String> {
    let value = env::var_os(name)?.to_string_lossy().into_owned();
    Some(value).filter(|value| !value.is_empty())
}

/// Takes `.`, `..` and double slashes out of a path without a look at the disk.
pub fn clean_path(path: &str) -> PathBuf {
    let mut out = PathBuf::new();
    for part in Path::new(path).components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir if matches!(out.components().next_back(), Some(Component::Normal(_))) => {
                out.pop();
            }
            Component::ParentDir if out.has_root() => {}
            part => out.push(part),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_cleaned() {
        for (path, want) in [("/a//b/", "/a/b"), ("/a/./b/../c", "/a/c"), ("/../a", "/a"), ("../a", "../a"), ("/", "/")]
        {
            assert_eq!(clean_path(path).as_os_str(), want);
        }
    }

    /// The path of a unix socket is limited, and the message of the system does not say so.
    #[test]
    fn a_long_socket_path_is_named() {
        let sockets = |length| Sockets { dir: format!("/tmp/{}", "a".repeat(length)).into() };
        assert!(sockets(90).addresses().unwrap_err().to_string().contains("shorter path"));
        let fits = MAX_SOCKET_PATH - "/tmp/".len() - "/0123456789abcdef.sock".len();
        assert_eq!(sockets(fits).socket_path(ANY_ID).unwrap().len(), MAX_SOCKET_PATH);
    }
}
