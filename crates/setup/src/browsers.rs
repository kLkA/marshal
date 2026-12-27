use crate::extension::HOST_NAME;
use crate::{Paths, SetupError};
use std::path::PathBuf;

/// Every Chromium browser writes this file at its first start, next to its profiles.
const PROFILES_FILE: &str = "Local State";

/// One line of the table of supported browsers. The folders are relative to the folder for application settings:
/// `~/Library/Application Support` on macOS, `~/.config` on Linux.
pub(crate) struct Browser {
    pub name: &'static str,
    mac: Folders,
    linux: Folders,
}

struct Folders {
    /// Has the profiles of the browser.
    data: &'static str,
    /// Where the browser looks for programs. The first one counts.
    hosts: &'static [&'static str],
}

const fn same(folders: &'static [&'static str; 1]) -> Folders {
    Folders { data: folders[0], hosts: folders }
}

const BRAVE: &str = "BraveSoftware/Brave-Browser";

pub(crate) static BROWSERS: [Browser; 6] = [
    Browser { name: "chrome", mac: same(&["Google/Chrome"]), linux: same(&["google-chrome"]) },
    Browser { name: "chrome-beta", mac: same(&["Google/Chrome Beta"]), linux: same(&["google-chrome-beta"]) },
    Browser { name: "chromium", mac: same(&["Chromium"]), linux: same(&["chromium"]) },
    // Brave looks in the folder of Chrome. Its own folder is written too, in case Brave changes this.
    Browser {
        name: "brave",
        mac: Folders { data: BRAVE, hosts: &["Google/Chrome", BRAVE] },
        linux: Folders { data: BRAVE, hosts: &["google-chrome", BRAVE] },
    },
    Browser { name: "edge", mac: same(&["Microsoft Edge"]), linux: same(&["microsoft-edge"]) },
    Browser { name: "vivaldi", mac: same(&["Vivaldi"]), linux: same(&["vivaldi"]) },
];

/// Lists the names for `install --browser`.
pub fn browser_names() -> Vec<&'static str> {
    BROWSERS.iter().map(|browser| browser.name).collect()
}

impl Browser {
    fn folders(&self, paths: &Paths) -> &Folders {
        if paths.os == "darwin" {
            &self.mac
        } else {
            &self.linux
        }
    }

    /// Reports whether the browser was started. The folder alone says nothing: `install` creates the folder of Chrome for
    /// Brave.
    fn is_used(&self, paths: &Paths) -> bool {
        paths.config_dir.join(self.folders(paths).data).join(PROFILES_FILE).exists()
    }

    pub fn manifests(&self, paths: &Paths) -> Vec<PathBuf> {
        let file = |folder: &&str| {
            paths.config_dir.join(folder).join("NativeMessagingHosts").join(format!("{HOST_NAME}.json"))
        };
        self.folders(paths).hosts.iter().map(file).collect()
    }
}

/// Returns the named browsers, or the ones that are in use on this computer.
pub(crate) fn choose(paths: &Paths, names: &[String]) -> Result<Vec<&'static Browser>, SetupError> {
    if !["darwin", "linux"].contains(&paths.os.as_str()) {
        return Err(SetupError::Other(format!("{} is not supported, only macOS and Linux are", paths.os)));
    }
    if !names.is_empty() {
        let find = |name: &String| {
            let found = BROWSERS.iter().find(|browser| browser.name == name);
            found.ok_or_else(|| SetupError::UnknownBrowser(name.clone()))
        };
        return names.iter().map(find).collect();
    }
    let used: Vec<_> = BROWSERS.iter().filter(|browser| browser.is_used(paths)).collect();
    if used.is_empty() {
        return Err(SetupError::Other(format!(
            "no supported browser was started with profiles in {}; start the browser once, or name it with --browser: {}",
            paths.config_dir.display(),
            browser_names().join(", ")
        )));
    }
    Ok(used)
}
