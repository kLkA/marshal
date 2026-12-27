use crate::frame::{read_frame, write_frame, FrameError};
use marshal_protocol::{
    code, op, read_line, write_all, Error, Hello, LineError, Request, Response, MAX_REQUEST, VERSION,
};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

pub(crate) const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);
/// A request with the end of its line.
const MAX_REQUEST_LINE: usize = MAX_REQUEST + 1;

/// Starts the name of the socket for an extension that cannot tell its id.
pub(crate) const UNKNOWN_INSTANCE: &str = "unknown";

/// Matches the answers of the extension with the requests from the socket.
pub struct Bridge {
    output: Mutex<Box<dyn Write + Send>>,
    pending: Mutex<HashMap<String, Sender<Response>>>,
    requests: AtomicU64,
    /// It is true while another host serves a profile with the same id.
    pub(crate) same_id: AtomicBool,
}

fn locked<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Bridge {
    /// Writes the requests to the output.
    pub fn new(output: Box<dyn Write + Send>) -> Self {
        Bridge {
            output: Mutex::new(output),
            pending: Mutex::default(),
            requests: AtomicU64::new(0),
            same_id: AtomicBool::new(false),
        }
    }

    /// Passes the answers on until the input ends, and returns why it ended.
    pub fn read_answers(&self, input: &mut dyn Read) -> FrameError {
        loop {
            let frame = match read_frame(input) {
                Ok(frame) => frame,
                Err(error) => return error,
            };
            let Ok(response) = Response::from_message(&String::from_utf8_lossy(&frame)) else {
                continue;
            };
            let waiter = locked(&self.pending).remove(&response.id);
            if let Some(waiter) = waiter {
                let _ = waiter.send(response);
            }
        }
    }

    /// Answers one request on a connection.
    pub fn serve(&self, mut stream: UnixStream) {
        let line = read_line(&mut stream, MAX_REQUEST_LINE, Instant::now() + REQUEST_TIMEOUT);
        let response = match line {
            Ok(line) => self.answer(&line, Instant::now() + REQUEST_TIMEOUT),
            Err(LineError::Ended(MAX_REQUEST_LINE)) => {
                Response::failure("", code::TOO_LARGE, Error::TooLarge.to_string())
            }
            Err(_) => return,
        };
        let line = response.to_message() + "\n";
        let _ = write_all(&mut stream, line.as_bytes(), Instant::now() + REQUEST_TIMEOUT);
    }

    fn answer(&self, line: &[u8], deadline: Instant) -> Response {
        let request = match Request::from_message(&String::from_utf8_lossy(line)) {
            Ok(request) => request,
            Err(error) => return Response::failure("", code::BAD_REQUEST, error.to_string()),
        };
        let response = match request.op.as_str() {
            op::HELLO => match self.hello(deadline) {
                Ok(hello) => Response::success("", &hello.to_json()),
                Err(Error::Request { code, message }) => Response::failure("", &code, message),
                Err(error) => Response::failure("", code::FAILED, error.to_string()),
            },
            op::STATE | op::APPLY => self.round_trip(&request.op, request.args, deadline),
            other => Response::failure("", code::UNKNOWN_OP, format!("unknown op: {other}")),
        };
        Response { id: request.id, ..response }
    }

    /// Asks the extension who it is and adds what the host knows.
    pub(crate) fn hello(&self, deadline: Instant) -> Result<Hello, Error> {
        let response = self.round_trip(op::HELLO, None, deadline);
        if !response.ok && response.code.is_empty() {
            // An extension without codes does not know hello. The command must still be able to name the problem.
            return Ok(Hello { instance: UNKNOWN_INSTANCE.into(), host_protocol: VERSION, ..Default::default() });
        }
        if !response.ok {
            return Err(Error::Request { code: response.code, message: response.error });
        }
        let hello = response.value().and_then(|value| Hello::from_json(&value));
        let hello = hello.map_err(|error| Error::Other(error.to_string()))?;
        Ok(Hello { host_protocol: VERSION, same_id: self.same_id.load(Ordering::SeqCst), ..hello })
    }

    /// Sends a request under an id of its own: two programs can use the same one.
    fn round_trip(&self, op: &str, args: Option<String>, deadline: Instant) -> Response {
        let id = (self.requests.fetch_add(1, Ordering::SeqCst) + 1).to_string();
        let request = Request { id: id.clone(), op: op.into(), args };
        let (waiter, answers) = mpsc::channel();
        locked(&self.pending).insert(id.clone(), waiter);
        let sent = write_frame(&mut **locked(&self.output), request.to_message().as_bytes());
        let response = match sent {
            Ok(()) => answers
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
                .unwrap_or_else(|_| Response::failure("", code::TIMED_OUT, Error::TimedOut.to_string())),
            Err(Error::TooLarge) => Response::failure("", code::TOO_LARGE, Error::TooLarge.to_string()),
            Err(error) => Response::failure("", code::FAILED, error.to_string()),
        };
        locked(&self.pending).remove(&id);
        response
    }
}
