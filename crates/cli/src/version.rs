use crate::read::JSON;
use crate::{Call, Failure};
use marshal_client::VERSION;
use marshal_protocol::json::Members;

/// The build of the program, as the command version prints it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Build {
    /// The release that the source belongs to. A build between two releases has the last one, and the commit says which
    /// build it is.
    pub version: String,
    /// The commit and its time. They are empty when the build does not know them.
    pub commit: String,
    pub time: String,
    /// The source had a change that is in no commit.
    pub modified: bool,
    /// The version of the compiler.
    pub rust: String,
    pub os: String,
    pub arch: String,
}

impl Build {
    /// Returns one line, such as "marshal v0.0.3, commit 9d17213, rust 1.86.0, darwin/arm64".
    pub fn line(&self) -> String {
        let mut parts = vec![format!("marshal {}", self.version)];
        if !self.commit.is_empty() {
            parts.push(format!("commit {:.7}", self.commit));
        }
        parts.push(format!("rust {}", self.rust));
        parts.push(format!("{}/{}", self.os, self.arch));
        if self.modified {
            parts.push("modified".into());
        }
        parts.join(", ")
    }
}

pub(crate) fn version(call: &mut Call) -> Result<(), Failure> {
    let build = &call.app.build;
    if !call.flags.is_on(JSON) {
        call.out = build.line() + "\n";
        return Ok(());
    }
    let report = Members::new()
        .with("version", &build.version)
        .with_text("commit", &build.commit)
        .with_text("time", &build.time)
        .with("modified", build.modified)
        .with("rust", &build.rust)
        .with("os", &build.os)
        .with("arch", &build.arch)
        .with("protocol", VERSION);
    call.out = report.done().to_output();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::Build;

    #[test]
    fn the_line_of_a_build() {
        let release = Build {
            version: "v1.2.3".into(),
            rust: "1.86.0".into(),
            os: "linux".into(),
            arch: "amd64".into(),
            ..Default::default()
        };
        assert_eq!(release.line(), "marshal v1.2.3, rust 1.86.0, linux/amd64");
        let commit = "9d1721373fc7aa0011223344556677889900aabb".into();
        let changed = Build { commit, modified: true, ..release };
        assert_eq!(changed.line(), "marshal v1.2.3, commit 9d17213, rust 1.86.0, linux/amd64, modified");
    }
}
