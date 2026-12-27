//! `marshal` controls the tabs of a Chrome browser. The browser starts the same program as the native messaging host of
//! the extension.

use marshal::{system, this_build, EXTENSION};
use marshal_cli::{exit, App};
use marshal_protocol::text::{clean_lines, reason};
use marshal_protocol::{config_dir, home_dir, Sockets};
use marshal_setup::extension::ORIGIN_PREFIX;
use marshal_setup::Paths;
use std::env;
use std::io::{self, ErrorKind, Write};
use std::process;

fn main() {
    let code = run().unwrap_or_else(|message| {
        write(&mut io::stderr(), &format!("{}\n", clean_lines(&message)));
        exit::FAILED
    });
    process::exit(code);
}

fn run() -> Result<i32, String> {
    let sockets = Sockets::of_this_user().map_err(|error| error.to_string())?;
    let args: Vec<String> = env::args_os().skip(1).map(|arg| arg.to_string_lossy().into_owned()).collect();
    if args.first().is_some_and(|origin| origin.starts_with(ORIGIN_PREFIX)) {
        marshal_host::run(Box::new(io::stdin()), Box::new(io::stdout()), &sockets)?;
        return Ok(exit::OK);
    }

    let binary = env::current_exe().and_then(|path| path.canonicalize()).map_err(|error| reason(&error))?;
    let app = App {
        paths: Paths {
            os: system().into(),
            config_dir: config_dir()?,
            binary,
            socket_dir: sockets.dir.clone(),
            extension: EXTENSION,
        },
        transport: &sockets,
        build: this_build(),
        rules_path: home_dir()?.join(".config/marshal/rules.yaml").display().to_string(),
    };
    let answer = app.run(&args);
    write(&mut io::stdout(), &answer.stdout);
    write(&mut io::stderr(), &answer.stderr);
    Ok(answer.code)
}

/// Writes a text. When the reader is gone, as in `marshal tabs | head -1`, the program ends like other programs do: by
/// the signal for a broken pipe.
fn write(output: &mut dyn Write, text: &str) {
    let written = output.write_all(text.as_bytes()).and_then(|()| output.flush());
    if written.is_err_and(|error| error.kind() == ErrorKind::BrokenPipe) {
        // SAFETY: both calls take plain numbers. The default action of the signal ends the process.
        unsafe {
            libc::signal(libc::SIGPIPE, libc::SIG_DFL);
            libc::raise(libc::SIGPIPE);
        }
    }
}
