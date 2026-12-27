use crate::bridge::{Bridge, REQUEST_TIMEOUT, UNKNOWN_INSTANCE};
use crate::frame::FrameError;
use marshal_protocol::text::{os_error, quote};
use marshal_protocol::{lock, op, Error, Hello, Request, Sockets, Transport};
use std::fs::{self, DirBuilder, File, Permissions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const SOCKET_DIR_MODE: u32 = 0o700;
const SOCKET_MODE: u32 = 0o600;
const LOCK_RETRY_PERIOD: Duration = Duration::from_secs(1);
const PROOF_TIMEOUT: Duration = Duration::from_secs(5);
/// Follows the id in the name of the socket on which a copied profile is reported.
const COPY_SUFFIX: &str = "-copy";

/// What the threads of a host tell the first one.
enum Event {
    /// The browser closed the connection, or it broke.
    Ended(FrameError),
    Hello(Result<Hello, Error>),
    /// Says whether the extension behind the other host with the same id is alive.
    Proof(bool),
}

/// Asks the extension for the id of its profile and serves the socket of this id until the browser closes the
/// connection.
pub fn run(input: Box<dyn Read + Send>, output: Box<dyn Write + Send>, sockets: &Sockets) -> Result<(), String> {
    run_with(input, output, sockets, LOCK_RETRY_PERIOD)
}

/// The same with another time between two tries for the lock.
#[doc(hidden)]
pub fn run_with(
    mut input: Box<dyn Read + Send>,
    output: Box<dyn Write + Send>,
    sockets: &Sockets,
    retry: Duration,
) -> Result<(), String> {
    prepare_dir(sockets)?;
    let bridge = Arc::new(Bridge::new(output));
    let (sender, events) = mpsc::channel();
    let (reader, ended) = (bridge.clone(), sender.clone());
    thread::spawn(move || ended.send(Event::Ended(reader.read_answers(&mut *input))));

    let host = Host { bridge, sockets: sockets.clone(), sender, events, retry };
    let result = host.serve();
    match result {
        Ok(()) | Err(Stop::Ended(FrameError::Ended)) => Ok(()),
        Err(Stop::Ended(FrameError::Failed(message)) | Stop::Failed(message)) => Err(message),
    }
}

/// Why a host stops.
enum Stop {
    Ended(FrameError),
    Failed(String),
}

impl From<String> for Stop {
    fn from(message: String) -> Self {
        Stop::Failed(message)
    }
}

impl From<Error> for Stop {
    fn from(error: Error) -> Self {
        Stop::Failed(error.to_string())
    }
}

struct Host {
    bridge: Arc<Bridge>,
    sockets: Sockets,
    sender: Sender<Event>,
    events: Receiver<Event>,
    retry: Duration,
}

impl Host {
    fn serve(&self) -> Result<(), Stop> {
        let instance = self.ask_instance()?;
        let _served = if instance == UNKNOWN_INSTANCE {
            self.serve_first_free(UNKNOWN_INSTANCE)?
        } else {
            self.serve_own(&instance)?
        };
        loop {
            if let Event::Ended(error) = self.next()? {
                return Err(Stop::Ended(error));
            }
        }
    }

    fn next(&self) -> Result<Event, Stop> {
        self.events.recv().map_err(|error| Stop::Failed(error.to_string()))
    }

    fn ask_instance(&self) -> Result<String, Stop> {
        let (bridge, sender) = (self.bridge.clone(), self.sender.clone());
        thread::spawn(move || sender.send(Event::Hello(bridge.hello(Instant::now() + REQUEST_TIMEOUT))));
        loop {
            match self.next()? {
                Event::Ended(error) => return Err(Stop::Ended(error)),
                Event::Hello(hello) => {
                    let instance = hello?.instance;
                    if is_file_name(&instance) {
                        return Ok(instance);
                    }
                    return Err(Stop::Failed(format!(
                        "the extension gave the id {}, which is not valid",
                        quote(&instance)
                    )));
                }
                Event::Proof(_) => {}
            }
        }
    }

    /// Serves the socket of the id. While another host has it, there are two cases. After a reload of the extension the old
    /// host needs a moment to end, however long: this host waits. Or a profile folder was copied and both profiles run:
    /// this host then reports it on a socket of its own, and still waits. The extension of a host that is about to end is
    /// gone, so only an answer from it proves the second case. No time limit decides, because a slow computer would make
    /// it wrong.
    fn serve_own(&self, instance: &str) -> Result<Served, Stop> {
        let path = self.sockets.socket_path(instance)?;
        let mut _report = None;
        // The question can take long, and the lock must be tried in the meantime.
        let mut asked = false;
        loop {
            if let Some(served) = self.try_serve(&path)? {
                self.bridge.same_id.store(false, Ordering::SeqCst);
                return Ok(served);
            }
            if !asked {
                asked = true;
                let (sockets, sender) = (self.sockets.clone(), self.sender.clone());
                let (path, instance) = (path.clone(), instance.to_string());
                thread::spawn(move || sender.send(Event::Proof(extension_answers(&sockets, &path, &instance))));
            }
            match self.events.recv_timeout(self.retry) {
                Ok(Event::Ended(error)) => return Err(Stop::Ended(error)),
                Ok(Event::Proof(false)) => {
                    asked = false;
                    thread::sleep(self.retry);
                }
                Ok(Event::Proof(true)) => {
                    self.bridge.same_id.store(true, Ordering::SeqCst);
                    _report = self.serve_first_free(&format!("{instance}{COPY_SUFFIX}")).ok();
                }
                Ok(Event::Hello(_)) | Err(RecvTimeoutError::Timeout) => {}
                Err(error) => return Err(Stop::Failed(error.to_string())),
            }
        }
    }

    /// Serves the socket with this name and the first number that is free.
    fn serve_first_free(&self, name: &str) -> Result<Served, Stop> {
        let mut number = 1;
        loop {
            let path = self.sockets.socket_path(&format!("{name}{number}"))?;
            if let Some(served) = self.try_serve(&path)? {
                return Ok(served);
            }
            number += 1;
        }
    }

    fn try_serve(&self, path: &str) -> Result<Option<Served>, String> {
        serve(&self.bridge, path)
    }
}

/// The id becomes a file name, so it has only these characters.
fn is_file_name(id: &str) -> bool {
    (1..=32).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
}

/// Reports whether the extension behind another host is alive and has this id.
fn extension_answers(sockets: &Sockets, path: &str, instance: &str) -> bool {
    let request = Request { id: "same-id".into(), op: op::HELLO.into(), args: None };
    let response = sockets.call(path, &request, Instant::now() + PROOF_TIMEOUT);
    let hello = response.ok().filter(|response| response.ok).and_then(|response| response.value().ok());
    hello.and_then(|value| Hello::from_json(&value).ok()).is_some_and(|hello| hello.instance == instance)
}

/// A socket that is answered until this value is dropped.
struct Served {
    path: String,
    stopped: Arc<AtomicBool>,
    accepting: Option<JoinHandle<()>>,
    /// The socket goes before the lock, so a host never deletes the socket of the next one.
    _lock: File,
}

impl Drop for Served {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::SeqCst);
        // A connection wakes the thread that waits for one.
        let woken = UnixStream::connect(&self.path).is_ok();
        if let Some(accepting) = self.accepting.take().filter(|_| woken) {
            let _ = accepting.join();
        }
        let _ = fs::remove_file(&self.path);
    }
}

/// Answers on a socket. It returns `None` when another host has the lock of the socket.
fn serve(bridge: &Arc<Bridge>, path: &str) -> Result<Option<Served>, String> {
    let Some(lock) = lock::try_lock(path)? else {
        return Ok(None);
    };
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(os_error("remove", path, &error)),
        _ => {}
    }
    let listener = UnixListener::bind(path).map_err(|error| os_error("listen unix", path, &error))?;
    let stopped = Arc::new(AtomicBool::new(false));
    let mut served = Served { path: path.into(), stopped: stopped.clone(), accepting: None, _lock: lock };
    fs::set_permissions(path, Permissions::from_mode(SOCKET_MODE)).map_err(|error| os_error("chmod", path, &error))?;
    let bridge = bridge.clone();
    served.accepting = Some(thread::spawn(move || {
        for stream in listener.incoming() {
            if stopped.load(Ordering::SeqCst) {
                return;
            }
            match stream {
                Ok(stream) => {
                    let bridge = bridge.clone();
                    thread::spawn(move || bridge.serve(stream));
                }
                // For example, too many open files. A pause gives the other threads time to close theirs.
                Err(_) => thread::sleep(Duration::from_millis(50)),
            }
        }
    }));
    Ok(Some(served))
}

/// Makes the folder of the sockets, which only its owner can open.
fn prepare_dir(sockets: &Sockets) -> Result<(), String> {
    let dir = sockets.dir.display().to_string();
    let made = DirBuilder::new().recursive(true).mode(SOCKET_DIR_MODE).create(&sockets.dir);
    made.map_err(|error| os_error("mkdir", &dir, &error))?;
    let info = fs::symlink_metadata(&sockets.dir).map_err(|error| os_error("lstat", &dir, &error))?;
    if !info.is_dir() {
        return Err(format!("{dir} is not a folder"));
    }
    let mode = Permissions::from_mode(SOCKET_DIR_MODE);
    fs::set_permissions(&sockets.dir, mode).map_err(|error| os_error("chmod", &dir, &error))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_is_a_file_name() {
        for (id, want) in
            [("5f0c2d9a71b3e846", true), ("", false), ("../../evil", false), ("A", false), (&"a".repeat(33), false)]
        {
            assert_eq!(is_file_name(id), want, "{id}");
        }
    }

    /// Holds the socket like the host of an extension that was reloaded: the process still runs, and its extension is
    /// gone. However long it needs, the profile keeps its id and nothing is reported as a copy.
    #[test]
    fn a_slow_old_host_does_not_cost_the_id() {
        struct ClosedPipe;
        impl Write for ClosedPipe {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::ErrorKind::BrokenPipe.into())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        for (number, output) in
            [Box::new(ClosedPipe) as Box<dyn Write + Send>, Box::new(io::sink())].into_iter().enumerate()
        {
            let dir = format!("/tmp/marshal-slow-{}-{number}", std::process::id());
            let sockets = Sockets { dir: dir.clone().into() };
            prepare_dir(&sockets).unwrap();
            let path = sockets.socket_path("aaaa").unwrap();
            let old = serve(&Arc::new(Bridge::new(output)), &path).unwrap().unwrap();

            let (sender, events) = mpsc::channel();
            let own = sockets.clone();
            let host = thread::spawn(move || {
                let bridge = Arc::new(Bridge::new(Box::new(io::sink())));
                let host = Host { bridge, sockets: own, sender, events, retry: Duration::from_millis(10) };
                host.serve_own("aaaa").is_ok()
            });
            thread::sleep(Duration::from_millis(200));
            let names: Vec<_> = fs::read_dir(&dir).unwrap().flatten().map(|entry| entry.file_name()).collect();
            assert!(!names.iter().any(|name| name.to_string_lossy().contains(COPY_SUFFIX)), "{names:?}");
            assert!(!host.is_finished());
            drop(old);
            assert!(host.join().unwrap());
            fs::remove_dir_all(&dir).unwrap();
        }
    }
}
