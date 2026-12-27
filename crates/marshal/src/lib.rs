//! The parts of the program `marshal` that belong to one build: the files that it carries, and its version.
//! Programs that want to control the browser use the crate `marshal-client`.

use marshal_cli::Build;
use marshal_setup::extension::Files;

macro_rules! files {
    ($folder:literal: $($name:literal),+ $(,)?) => {
        &[$(($name, include_bytes!(concat!("../../../", $folder, "/", $name)))),+]
    };
}

/// The files of the browser extension.
pub const EXTENSION: Files =
    files!["extension": "background.js", "identity.js", "manifest.json", "options.html", "options.js"];

/// The example rules.
pub const EXAMPLE_RULES: &str = include_str!("../../../examples/rules.yaml");

/// The skill for AI agents.
pub const SKILL: &str = include_str!("../../../skills/marshal/SKILL.md");

/// The build of this program.
pub fn this_build() -> Build {
    Build {
        version: concat!("v", env!("CARGO_PKG_VERSION")).into(),
        commit: env!("MARSHAL_COMMIT").into(),
        time: env!("MARSHAL_TIME").into(),
        modified: env!("MARSHAL_MODIFIED") == "true",
        rust: env!("MARSHAL_RUST").into(),
        os: system().into(),
        arch: match std::env::consts::ARCH {
            "aarch64" => "arm64",
            "x86_64" => "amd64",
            other => other,
        }
        .into(),
    }
}

/// The name of the system as in the output of `marshal version`.
pub fn system() -> &'static str {
    match std::env::consts::OS {
        "macos" => "darwin",
        other => other,
    }
}
