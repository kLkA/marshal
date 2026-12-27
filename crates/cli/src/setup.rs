//! The commands around the installation, and the completion.

use crate::completion::{self, Command, Flag};
use crate::flags::Flags;
use crate::help::COMMANDS;
use crate::read::{json_flag, JSON};
use crate::{change, failed, usage, App, Call, Failure};
use marshal_client::{Error, VERSION};
use marshal_protocol::json::{list, Members, Value};
use marshal_protocol::text::{clean, clean_lines, quote};
use marshal_rules::{Config, COLORS};
use marshal_setup::{browser_names, is_healthy, Check, File, SetupError};

const BROWSER: &str = "browser";

pub fn install_flags(_: &App, flags: &mut Flags) {
    let names = browser_names().join(", ");
    flags.text(BROWSER, "", format!("register in this `browser` only, can be repeated: {names}"));
    flags.switch(change::FORCE, "also replace the registration of another marshal program");
    flags.switch(change::DRY_RUN, "print the files and write nothing");
    json_flag(flags);
}

pub fn uninstall_flags(_: &App, flags: &mut Flags) {
    flags.switch(change::DRY_RUN, "print the files and remove nothing");
    json_flag(flags);
}

pub fn install(call: &mut Call) -> Result<(), Failure> {
    let (force, dry_run) = (call.flags.is_on(change::FORCE), call.flags.is_on(change::DRY_RUN));
    let files = match marshal_setup::install(&call.app.paths, call.flags.given(BROWSER), force, dry_run) {
        Ok(files) => files,
        Err(error @ SetupError::UnknownBrowser(_)) => return usage(error.to_string()),
        Err(error) => return failed(error.to_string()),
    };
    print_files(call, &files, dry_run);
    if !dry_run && !call.flags.is_on(JSON) {
        let dir = call.app.paths.extension_dir();
        call.out += &format!(
            "
next, in each browser profile:
  first time: open chrome://extensions, turn on Developer mode, click \"Load unpacked\" and choose
              {}
  update:     open chrome://extensions and click the reload button of marshal
then: marshal doctor
",
            dir.display()
        );
    }
    Ok(())
}

pub fn uninstall(call: &mut Call) -> Result<(), Failure> {
    let dry_run = call.flags.is_on(change::DRY_RUN);
    let files = marshal_setup::uninstall(&call.app.paths, dry_run).or_else(|error| failed(error.to_string()))?;
    print_files(call, &files, dry_run);
    if !dry_run && !call.flags.is_on(JSON) {
        call.out += "\nnext: remove marshal in chrome://extensions, then delete this program\n";
    }
    Ok(())
}

fn print_files(call: &mut Call, files: &[File], dry_run: bool) {
    if call.flags.is_on(JSON) {
        let one = |file: &File| {
            Members::new().with("action", file.action).with("path", &file.path).with_text("note", &file.note).done()
        };
        call.out = Members::new().with("dry_run", dry_run).with("files", list(files, one)).done().to_output();
        return;
    }
    for file in files {
        call.out += &format!("{}\t{}", file.action, clean(&file.path));
        if !file.note.is_empty() {
            call.out += &format!("\t{}", clean(&file.note));
        }
        call.out.push('\n');
    }
    if dry_run {
        call.out += &format!("{} files or folders{}\n", files.len(), change::DRY_RUN_SUFFIX);
    }
}

pub fn doctor(call: &mut Call) -> Result<(), Failure> {
    let app = call.app;
    let mut checks = marshal_setup::doctor(&app.paths, app.transport, call.deadline);
    checks.push(check_rules(&app.rules_path));
    let healthy = is_healthy(&checks);
    let program = app.paths.binary.display().to_string();
    let version = &app.build.version;
    if call.flags.is_on(JSON) {
        let one = |check: &Check| -> Value {
            let members = Members::new().with("name", &check.name).with("ok", check.ok);
            members.with("detail", &check.detail).with_text("next", &check.next).done()
        };
        let report = Members::new().with("ok", healthy).with("program", &program).with("version", version);
        call.out = report.with("protocol", VERSION).with("checks", list(&checks, one)).done().to_output();
    } else {
        call.out = format!("marshal {version}, protocol {VERSION}, {}\n", clean(&program));
        for check in &checks {
            let mark = if check.ok { "ok     " } else { "problem" };
            // A detail can have several lines. The later ones are indented, so none looks like a check of its own.
            let detail = clean_lines(&check.detail).replace('\n', "\n         ");
            call.out += &format!("{mark}  {}: {detail}\n", check.name);
            if !check.next.is_empty() {
                call.out += &format!("         next: {}\n", clean(&check.next));
            }
        }
    }
    if healthy {
        Ok(())
    } else {
        Err(Failure::Unhealthy)
    }
}

fn check_rules(path: &str) -> Check {
    let check =
        |ok: bool, detail: String, next: &str| Check { name: "rules file".into(), ok, detail, next: next.into() };
    match Config::load(path) {
        Err(Error::NoRulesFile(_)) => {
            let detail = format!("none at {path}; only sync needs it, and without it no group is protected");
            check(true, detail, "")
        }
        Err(error) => check(false, error.to_string(), "correct the file"),
        Ok(config) if config.protected.is_empty() => check(true, path.into(), ""),
        Ok(config) => {
            let quoted: Vec<String> = config.protected.iter().map(|prefix| quote(prefix)).collect();
            check(true, format!("{path}, protected: {}", quoted.join(", ")), "")
        }
    }
}

pub fn completion(call: &mut Call) -> Result<(), Failure> {
    let words = |flag: &str| match flag {
        change::COLOR => COLORS.to_vec(),
        BROWSER => browser_names(),
        _ => Vec::new(),
    };
    let describe = |command: &crate::help::Command| {
        let is_own = command.name == "completion";
        Command {
            name: command.name.into(),
            help: command.summary.into(),
            flags: command.flags(call.app).all().iter().map(|flag| Flag::of(flag, words(flag.name))).collect(),
            words: if is_own { completion::SHELLS.to_vec() } else { Vec::new() },
            file: false,
        }
    };
    let commands: Vec<Command> = COMMANDS.iter().map(describe).collect();
    let root = [Flag { name: "version".into(), help: "print the version".into(), ..Default::default() }];
    match completion::script(&call.flags.args()[0], "marshal", &root, &commands) {
        Ok(script) => {
            call.out = script;
            Ok(())
        }
        Err(message) => usage(message),
    }
}
