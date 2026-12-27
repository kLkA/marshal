//! Install, uninstall and doctor in a scratch folder.

use marshal_client::{State, VERSION};
use marshal_protocol::{json, lock};
use marshal_setup::{browser_names, doctor, extension, install, is_healthy, uninstall, Check, File, Paths, SetupError};
use marshal_testing::{soon, FakeBrowser, FakeTransport, TempDir};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

const EXTENSION: extension::Files = &[("background.js", b"new"), ("manifest.json", b"{}")];

/// A home where these browsers were started.
fn computer(dir: &TempDir, os: &str, used: &[&str]) -> Paths {
    let config = dir.path();
    let binary = dir.write("bin/marshal", "");
    for folder in used {
        dir.write(&format!("{folder}/Local State"), "{}");
    }
    let socket_dir = config.join("marshal/run");
    Paths { os: os.into(), config_dir: config.into(), binary, socket_dir, extension: EXTENSION }
}

fn manifest_path(paths: &Paths, folder: &str) -> PathBuf {
    paths.config_dir.join(folder).join("NativeMessagingHosts/io.github.klka.marshal.json")
}

fn program_in(path: &Path) -> String {
    json::parse(&fs::read_to_string(path).unwrap()).unwrap().text("path").unwrap()
}

fn text(path: &Path) -> String {
    path.display().to_string()
}

#[test]
fn every_browser_has_its_folders() {
    let table = [
        ("darwin", "chrome", &["Google/Chrome"][..]),
        ("darwin", "chrome-beta", &["Google/Chrome Beta"]),
        ("darwin", "chromium", &["Chromium"]),
        ("darwin", "brave", &["Google/Chrome", "BraveSoftware/Brave-Browser"]),
        ("darwin", "edge", &["Microsoft Edge"]),
        ("darwin", "vivaldi", &["Vivaldi"]),
        ("linux", "chrome", &["google-chrome"]),
        ("linux", "chrome-beta", &["google-chrome-beta"]),
        ("linux", "chromium", &["chromium"]),
        ("linux", "brave", &["google-chrome", "BraveSoftware/Brave-Browser"]),
        ("linux", "edge", &["microsoft-edge"]),
        ("linux", "vivaldi", &["vivaldi"]),
    ];
    assert_eq!(table.len(), 2 * browser_names().len());
    for (os, name, folders) in table {
        let dir = TempDir::new();
        let paths = computer(&dir, os, &[]);
        let files = install(&paths, &[name.into()], false, false).unwrap();
        let mut want = vec![paths.extension_dir()];
        want.extend(folders.iter().map(|folder| manifest_path(&paths, folder)));
        assert_eq!(files.iter().map(|file| PathBuf::from(&file.path)).collect::<Vec<_>>(), want);
        for path in &want[1..] {
            let program = text(&paths.binary);
            // The browser starts the program for no other extension.
            let manifest = format!(
                "{{\n  \"name\": \"io.github.klka.marshal\",\n  \"description\": \"marshal native messaging host\",\n  \"path\": \"{program}\",\n  \"type\": \"stdio\",\n  \"allowed_origins\": [\n    \"chrome-extension://nlnpomfbfilnajimlcfmnleanckhfnfc/\"\n  ]\n}}"
            );
            assert_eq!(fs::read_to_string(path).unwrap(), manifest);
        }
    }
}

#[test]
fn install_takes_the_browsers_in_use() {
    let dir = TempDir::new();
    let paths = computer(&dir, "linux", &["chromium", "vivaldi"]);
    let files = install(&paths, &[], false, true).unwrap();
    let found: Vec<_> = files[1..].iter().map(|file| PathBuf::from(&file.path)).collect();
    assert_eq!(found, [manifest_path(&paths, "chromium"), manifest_path(&paths, "vivaldi")]);
    assert!(files.iter().all(|file| !Path::new(&file.path).exists()), "the dry run wrote a file");

    let unknown = install(&paths, &["safari".into()], false, false);
    assert_eq!(unknown, Err(SetupError::UnknownBrowser("safari".into())));
    let empty = TempDir::new();
    let error = install(&computer(&empty, "linux", &[]), &[], false, false).unwrap_err();
    assert!(error.to_string().contains("--browser"));
    assert!(install(&computer(&TempDir::new(), "windows", &[]), &["chrome".into()], false, false).is_err());
}

#[test]
fn uninstall_removes_what_was_written() {
    let dir = TempDir::new();
    let paths = computer(&dir, "darwin", &["Google/Chrome", "Vivaldi"]);
    let rules = dir.write("marshal/rules.yaml", "groups: []");
    install(&paths, &[], false, false).unwrap();
    dir.write("marshal/run/aaaa.sock", "");
    dir.write("marshal/run/aaaa.sock.lock", "");

    let planned = uninstall(&paths, true).unwrap();
    assert!(manifest_path(&paths, "Vivaldi").exists(), "the dry run removed a file");
    let removed = uninstall(&paths, false).unwrap();
    assert_eq!((planned, removed.len()), (removed.clone(), 4));
    assert!(removed.iter().all(|file| !Path::new(&file.path).exists()));
    assert!(rules.exists(), "the rules file of the person is gone");
    assert_eq!(uninstall(&paths, false), Ok(vec![]));
}

fn problems(checks: &[Check]) -> BTreeMap<String, String> {
    checks.iter().filter(|check| !check.ok).map(|check| (check.name.clone(), check.next.clone())).collect()
}

#[test]
fn the_registration_of_another_program_stays() {
    let dir = TempDir::new();
    let paths = computer(&dir, "linux", &["chromium"]);
    let other = Paths { binary: dir.write("other/marshal", ""), ..paths.clone() };
    install(&other, &[], false, false).unwrap();
    let manifest = manifest_path(&paths, "chromium");
    let program = text(&other.binary);

    let note = format!("belongs to {program}");
    assert_eq!(uninstall(&paths, false), Ok(vec![File { action: "keep", path: text(&manifest), note }]));
    assert_eq!(extension::is_current(EXTENSION, &paths.extension_dir()), Ok(true));
    // Install does not take the registration over either.
    let refused = SetupError::OtherProgram { path: text(&manifest), binary: program.clone() };
    assert_eq!(install(&paths, &[], false, false), Err(refused));
    assert_eq!(program_in(&manifest), program);
    let checks = doctor(&paths, &FakeTransport::default(), soon());
    assert!(problems(&checks)["registered in chromium"].contains("--force"));
    let files = install(&paths, &[], true, false).unwrap();
    assert_eq!(files[1].note, format!("replaces {program}"));
    assert_eq!(program_in(&manifest), text(&paths.binary));
}

#[test]
fn the_sockets_of_running_hosts_stay() {
    let dir = TempDir::new();
    let paths = computer(&dir, "linux", &[]);
    for name in ["dead.sock", "dead.sock.lock", "running.sock", "running.sock.lock"] {
        dir.write(&format!("marshal/run/{name}"), "");
    }
    let running = text(&paths.socket_dir.join("running.sock"));
    let held = lock::try_lock(&running).unwrap().unwrap();
    let files = uninstall(&paths, false).unwrap();
    assert_eq!((files.len(), files[0].action, &files[0].path), (1, "keep", &running));
    let mut left: Vec<_> = fs::read_dir(&paths.socket_dir).unwrap().flatten().map(|entry| entry.file_name()).collect();
    left.sort();
    assert_eq!(left, ["running.sock", "running.sock.lock"]);
    drop(held);
    uninstall(&paths, false).unwrap();
    assert!(!paths.socket_dir.exists());
}

/// The registration for Brave creates the folder of Chrome. This does not make Chrome a browser in use.
#[test]
fn brave_does_not_make_chrome_a_browser_in_use() {
    for os in ["darwin", "linux"] {
        let dir = TempDir::new();
        let paths = computer(&dir, os, &[]);
        install(&paths, &["brave".into()], false, false).unwrap();
        assert!(install(&paths, &[], false, true).is_err());
    }
}

#[test]
fn doctor_names_the_next_step() {
    let dir = TempDir::new();
    let paths = computer(&dir, "linux", &[]);
    let nobody = FakeTransport::default();
    let found = problems(&doctor(&paths, &nobody, soon()));
    assert_eq!(found.keys().collect::<Vec<_>>(), ["browser", "connected profile", "extension files"]);

    dir.write("chromium/Local State", "{}");
    let found = problems(&doctor(&paths, &nobody, soon()));
    assert!(found["registered in chromium"].contains("marshal install"));

    install(&paths, &[], false, false).unwrap();
    let found = problems(&doctor(&paths, &nobody, soon()));
    assert_eq!(found.len(), 1);
    assert!(found["connected profile"].contains(&text(&paths.extension_dir())));

    let browser = FakeBrowser::new("aaaa", &State::default());
    let running = FakeTransport::only(&browser);
    assert!(is_healthy(&doctor(&paths, &running, soon())));
    browser.change_hello(|hello| hello.protocol = VERSION - 1);
    assert!(problems(&doctor(&paths, &running, soon()))["connected profile"].contains("reload"));
    browser.change_hello(|hello| (hello.protocol, hello.same_id) = (VERSION, true));
    assert!(problems(&doctor(&paths, &running, soon()))["connected profile"].contains("Make a new id"));

    fs::write(paths.extension_dir().join("background.js"), "old").unwrap();
    let moved = Paths { binary: paths.binary.with_extension("moved"), ..paths };
    let found = problems(&doctor(&moved, &nobody, soon()));
    assert!(found.contains_key("extension files") && found.contains_key("registered in chromium"));
}

#[test]
fn the_extension_leaves_other_files_alone() {
    let dir = TempDir::new();
    let folder = dir.path().join("a/extension");
    assert_eq!(extension::is_current(EXTENSION, &folder), Ok(false));
    extension::export(EXTENSION, &folder).unwrap();
    assert_eq!(extension::is_current(EXTENSION, &folder), Ok(true));
    let own = dir.write("a/extension/notes.txt", "");
    extension::remove(EXTENSION, &folder).unwrap();
    let left: Vec<_> = fs::read_dir(&folder).unwrap().flatten().map(|entry| entry.path()).collect();
    assert_eq!(left, [own]);
}
