//! A scratch home with its own configuration and browser profiles, and the real program.
// Each test program uses only a part of this.
#![allow(dead_code)]

use marshal_client::json;
use marshal_client::Request;
use marshal_host::{read_frame, write_frame};
use marshal_testing::{FakeBrowser, TempDir};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub const PROGRAM: &str = env!("CARGO_BIN_EXE_marshal");
/// The first argument that the browser gives to the program.
const ORIGIN: &str = "chrome-extension://nlnpomfbfilnajimlcfmnleanckhfnfc/";

pub struct Machine {
    pub home: TempDir,
}

impl Machine {
    pub fn new() -> Self {
        Machine { home: TempDir::new() }
    }

    /// The folder for the settings of programs, below the home folder.
    pub fn config(&self) -> PathBuf {
        let folder = if cfg!(target_os = "macos") { "Library/Application Support" } else { ".config" };
        self.home.path().join(folder)
    }

    /// Prepares a command that knows only this home.
    pub fn command(&self, program: impl AsRef<Path>) -> Command {
        let mut command = Command::new(program.as_ref());
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("XDG_") {
                command.env_remove(name);
            }
        }
        command.env("HOME", self.home.path()).current_dir(self.home.path());
        command
    }

    /// Runs the program and returns its exit code, the standard output and after it the standard error.
    pub fn run(&self, args: &[&str]) -> (i32, String) {
        let output = self.command(PROGRAM).args(args).output().unwrap();
        let text = [output.stdout, output.stderr].concat();
        (output.status.code().unwrap(), String::from_utf8(text).unwrap())
    }

    /// Waits until this number of profiles is connected, and returns the answer of `marshal profiles --json`.
    pub fn wait_for_profiles(&self, count: usize) -> Vec<json::Value> {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let (_, output) = self.run(&["profiles", "--json"]);
            if let Ok(json::Value::List(profiles)) = json::parse(&output) {
                if profiles.len() == count {
                    return profiles;
                }
            }
            assert!(Instant::now() < deadline, "{count} profiles did not connect: {output}");
            thread::sleep(Duration::from_millis(50));
        }
    }

    /// Starts the program like the browser does, with a fake browser behind it.
    pub fn connect(&self, browser: FakeBrowser) -> Connection {
        let mut host = self.command(PROGRAM).arg(ORIGIN).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
        let (mut input, mut output) = (host.stdin.take().unwrap(), host.stdout.take().unwrap());
        let (closer, closed) = std::sync::mpsc::channel::<()>();
        let extension = thread::spawn(move || {
            while let Ok(frame) = read_frame(&mut output) {
                let request = Request::from_message(&String::from_utf8(frame).unwrap()).unwrap();
                let response = browser.answer(&request).to_message();
                if write_frame(&mut input, response.as_bytes()).is_err() {
                    break;
                }
            }
            // The input stays open until the test ends.
            let _ = closed.recv();
        });
        Connection { host, closer: Some(closer), extension: Some(extension) }
    }
}

/// A running host. It is stopped when this value is dropped.
pub struct Connection {
    host: Child,
    closer: Option<std::sync::mpsc::Sender<()>>,
    extension: Option<JoinHandle<()>>,
}

impl Drop for Connection {
    fn drop(&mut self) {
        let _ = self.host.kill();
        let _ = self.host.wait();
        self.closer = None;
        if let Some(extension) = self.extension.take() {
            let _ = extension.join();
        }
    }
}
