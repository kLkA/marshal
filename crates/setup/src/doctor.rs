use crate::browsers::choose;
use crate::install::registered;
use crate::{extension, Paths};
use marshal_client::{profiles, Transport};
use std::path::Path;
use std::time::Instant;

/// One line of the report of the doctor.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Check {
    pub name: String,
    pub ok: bool,
    pub detail: String,
    /// The step to do. It is empty when `ok` is true.
    pub next: String,
}

/// Ends the state in which two profiles have one id.
pub const NEW_ID_STEP: &str = "in the copied profile open chrome://extensions, then Details and Extension options of marshal, and click \"Make a new id\"";
const RUN_INSTALL: &str = "run: marshal install";
const RELOAD_STEP: &str = "click the reload button of marshal in chrome://extensions";

impl Check {
    fn good(name: &str, detail: String) -> Self {
        Check { name: name.into(), ok: true, detail, next: String::new() }
    }

    fn problem(name: &str, detail: String, next: impl Into<String>) -> Self {
        Check { name: name.into(), ok: false, detail, next: next.into() }
    }
}

/// Reports whether every check is good.
pub fn is_healthy(checks: &[Check]) -> bool {
    checks.iter().all(|check| check.ok)
}

/// Checks the way from the program to the browser, in the order of the installation.
pub fn doctor(paths: &Paths, transport: &dyn Transport, deadline: Instant) -> Vec<Check> {
    let mut checks = vec![check_extension(paths)];
    checks.extend(check_browsers(paths));
    checks.extend(check_profiles(paths, transport, deadline));
    checks
}

fn check_extension(paths: &Paths) -> Check {
    const NAME: &str = "extension files";
    let dir = paths.extension_dir();
    let shown = dir.display().to_string();
    match extension::is_current(paths.extension, &dir) {
        Err(message) => Check::problem(NAME, message, RUN_INSTALL),
        Ok(_) if !dir.exists() => Check::problem(NAME, format!("missing: {shown}"), RUN_INSTALL),
        Ok(false) => {
            Check::problem(NAME, format!("of another version: {shown}"), format!("{RUN_INSTALL}, then {RELOAD_STEP}"))
        }
        Ok(true) => Check::good(NAME, shown),
    }
}

fn check_browsers(paths: &Paths) -> Vec<Check> {
    let used = match choose(paths, &[]) {
        Ok(used) => used,
        Err(error) => return vec![Check::problem("browser", error.to_string(), "start a supported browser once")],
    };
    let check = |name: &str, path: &Path| {
        let name = format!("registered in {name}");
        let shown = path.display();
        match registered(path) {
            Err(message) => Check::problem(&name, message, RUN_INSTALL),
            Ok(binary) if binary.is_empty() => {
                Check::problem(&name, format!("missing or not valid: {shown}"), RUN_INSTALL)
            }
            Ok(binary) if paths.belongs_to_other(&binary) => Check::problem(
                &name,
                format!("{shown} names another program: {binary}"),
                "use that program, or run: marshal install --force",
            ),
            Ok(binary) if Path::new(&binary) != paths.binary => {
                Check::problem(&name, format!("{shown} names a program that is gone: {binary}"), RUN_INSTALL)
            }
            Ok(_) => Check::good(&name, shown.to_string()),
        }
    };
    // The browser reads only the first folder of the list.
    used.iter().map(|browser| check(browser.name, &browser.manifests(paths)[0])).collect()
}

fn check_profiles(paths: &Paths, transport: &dyn Transport, deadline: Instant) -> Vec<Check> {
    const NAME: &str = "connected profile";
    let profiles = match profiles(transport, deadline) {
        Ok(profiles) => profiles,
        Err(error) => return vec![Check::problem(NAME, error.to_string(), "follow the message")],
    };
    if profiles.is_empty() {
        let dir = paths.extension_dir();
        let next = format!(
            "start the browser, open chrome://extensions, turn on Developer mode, click \"Load unpacked\" and choose {}; when the extension is there already, click its reload button",
            dir.display()
        );
        return vec![Check::problem(NAME, "none".into(), next)];
    }
    let check = |profile: &marshal_client::Profile| {
        let problem = format!("{}: {}", profile.name, profile.problem);
        if profile.same_id {
            Check::problem(NAME, problem, NEW_ID_STEP)
        } else if profile.problem.is_empty() {
            Check::good(NAME, format!("{} ({}, id {})", profile.name, profile.browser, profile.id))
        } else {
            Check::problem(NAME, problem, format!("{RUN_INSTALL}, then {RELOAD_STEP}"))
        }
    };
    profiles.iter().map(check).collect()
}
