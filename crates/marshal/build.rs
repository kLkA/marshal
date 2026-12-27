//! Gives the program the commit, its time and the version of the compiler. Without a repository the commit is empty.

use std::env;
use std::path::Path;
use std::process::Command;

fn main() {
    let own = env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
    let root = Path::new(&own).join("../..");
    // Each of these files can change what the build must know.
    for path in ["crates", "extension", "examples", "skills", "Cargo.toml", "Cargo.lock"] {
        println!("cargo::rerun-if-changed={}", root.join(path).display());
    }
    if let Some(log) = git(&root, &["rev-parse", "--path-format=absolute", "--git-path", "logs/HEAD"]) {
        if Path::new(&log).exists() {
            println!("cargo::rerun-if-changed={log}");
        }
    }

    // A folder inside the repository of something else has another top.
    let top = git(&root, &["rev-parse", "--show-toplevel"]).and_then(|top| Path::new(&top).canonicalize().ok());
    let in_repository = top.is_some() && top == root.canonicalize().ok();
    let ask = |args: &[&str]| git(&root, args).filter(|_| in_repository).unwrap_or_default();
    println!("cargo::rustc-env=MARSHAL_COMMIT={}", ask(&["rev-parse", "HEAD"]));
    let time = ask(&["show", "-s", "--format=%cd", "--date=format-local:%Y-%m-%dT%H:%M:%SZ", "HEAD"]);
    println!("cargo::rustc-env=MARSHAL_TIME={time}");
    // `cargo install --git` leaves a file of its own in the checkout.
    let modified = ask(&["status", "--porcelain"]).lines().any(|line| line != "?? .cargo-ok");
    println!("cargo::rustc-env=MARSHAL_MODIFIED={modified}");

    let rustc = env::var("RUSTC").unwrap_or_else(|_| "rustc".into());
    let version = output(Command::new(rustc).arg("--version")).unwrap_or_default();
    println!("cargo::rustc-env=MARSHAL_RUST={}", version.split(' ').nth(1).unwrap_or("unknown"));
}

fn git(dir: &Path, args: &[&str]) -> Option<String> {
    output(Command::new("git").arg("-C").arg(dir).args(args).env("TZ", "UTC").env("GIT_OPTIONAL_LOCKS", "0"))
}

fn output(command: &mut Command) -> Option<String> {
    let output = command.output().ok().filter(|output| output.status.success())?;
    Some(String::from_utf8_lossy(&output.stdout).trim().to_string())
}
