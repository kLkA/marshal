//! The native messaging host: it passes requests from a unix socket to the extension and the answers back.

mod bridge;
mod frame;
mod run;

pub use bridge::Bridge;
pub use frame::{read_frame, write_frame, FrameError};
pub use run::{run, run_with};
