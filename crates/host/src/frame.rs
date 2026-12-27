use marshal_protocol::text::reason;
use marshal_protocol::{Error, MAX_REQUEST};
use std::fmt;
use std::io::{self, Read, Write};

const HEADER_SIZE: usize = 4;
const MAX_INCOMING_FRAME: usize = 64 << 20;

/// Why no whole frame came.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FrameError {
    /// The input ended, which is how the browser ends a host.
    Ended,
    Failed(String),
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FrameError::Ended => f.write_str("the input ended"),
            FrameError::Failed(message) => f.write_str(message),
        }
    }
}

/// Reads one native messaging frame: four bytes with the length, then the message.
pub fn read_frame(input: &mut dyn Read) -> Result<Vec<u8>, FrameError> {
    let header = read_exactly(input, HEADER_SIZE)?;
    let size = header.try_into().map(u32::from_ne_bytes).unwrap_or_default() as usize;
    if size > MAX_INCOMING_FRAME {
        return Err(FrameError::Failed(format!("a frame of {size} bytes is over the limit")));
    }
    read_exactly(input, size)
}

fn read_exactly(input: &mut dyn Read, size: usize) -> Result<Vec<u8>, FrameError> {
    let mut content = Vec::new();
    input.take(size as u64).read_to_end(&mut content).map_err(|error| FrameError::Failed(reason(&error)))?;
    match content.len() {
        read if read == size => Ok(content),
        0 => Err(FrameError::Ended),
        _ => Err(FrameError::Failed("unexpected EOF".into())),
    }
}

/// Writes one native messaging frame. A payload over the limit writes nothing.
pub fn write_frame(output: &mut dyn Write, payload: &[u8]) -> Result<(), Error> {
    if payload.len() > MAX_REQUEST {
        return Err(Error::TooLarge);
    }
    let mut frame = (payload.len() as u32).to_ne_bytes().to_vec();
    frame.extend_from_slice(payload);
    let written: io::Result<()> = output.write_all(&frame).and_then(|()| output.flush());
    written.map_err(|error| Error::Other(reason(&error)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_come_back() {
        let mut buffer = Vec::new();
        for payload in [&b"{\"id\":\"1\"}"[..], b"", b"{}"] {
            write_frame(&mut buffer, payload).unwrap();
        }
        assert_eq!(&buffer[..4], 10_u32.to_ne_bytes());
        let mut input = buffer.as_slice();
        for want in [&b"{\"id\":\"1\"}"[..], b"", b"{}"] {
            assert_eq!(read_frame(&mut input).unwrap(), want);
        }
        assert_eq!(read_frame(&mut input), Err(FrameError::Ended));
    }

    #[test]
    fn a_large_payload_writes_nothing() {
        let mut buffer = Vec::new();
        assert_eq!(write_frame(&mut buffer, &vec![b' '; MAX_REQUEST + 1]), Err(Error::TooLarge));
        assert!(buffer.is_empty());
        write_frame(&mut buffer, &vec![b' '; MAX_REQUEST]).unwrap();
    }

    #[test]
    fn a_broken_frame_is_an_error() {
        for input in [&b"\x01"[..], b"\xff\xff\xff\xff", b"\x05\x00\x00\x00{}"] {
            assert!(matches!(read_frame(&mut &*input), Err(FrameError::Failed(_))), "{input:?}");
        }
    }
}
