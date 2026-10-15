use std::path::{Path, PathBuf};

pub(super) fn run_as_application() -> bool {
    #[cfg(target_os = "macos")]
    {
        const CHILD: &str = "ACACIA_VIDEO_APPLICATION_QUALIFICATION";
        if std::env::var_os(CHILD).is_none() {
            // A command-line process can have its requested thread QoS clamped
            // to default priority. Qualify the packaged application's resource
            // policy; retain the same workload and wall-time thresholds.
            let status = std::process::Command::new("/usr/sbin/taskpolicy")
                .arg("-a")
                .arg(std::env::current_exe().unwrap())
                .args([
                    "session::tests::combined_workload::full_hd_video_and_time_stretch_release_soak",
                    "--ignored", "--exact", "--nocapture",
                ])
                .env(CHILD, "1")
                .status()
                .expect("launch macOS application-policy qualification");
            assert!(
                status.success(),
                "application-policy workload failed: {status}"
            );
            return true;
        }
        println!("qualification process policy=macOS application (taskpolicy -a)");
    }
    false
}

pub(super) struct Inputs {
    revision: String,
    fixture: PathBuf,
    fixture_blob: String,
}

impl Inputs {
    pub(super) fn record(path: &Path, bytes: usize) -> Self {
        let revision = revision();
        let fixture_blob = git(&["hash-object", "--", path.to_str().expect("fixture path")]);
        println!(
            "qualification revision={revision}, fixture={}, fixture_git_blob={fixture_blob}, compressed_bytes={bytes}",
            path.display()
        );
        Self {
            revision,
            fixture: path.to_owned(),
            fixture_blob,
        }
    }

    pub(super) fn verify_unchanged(&self) {
        assert_eq!(
            self.revision,
            revision(),
            "source changed during qualification"
        );
        assert_eq!(
            self.fixture_blob,
            git(&["hash-object", "--", self.fixture.to_str().unwrap()]),
            "fixture changed during qualification"
        );
    }
}

fn revision() -> String {
    assert!(
        git(&["status", "--porcelain", "--untracked-files=no"]).is_empty(),
        "qualify a committed tree"
    );
    git(&["rev-parse", "HEAD"])
}

fn git(args: &[&str]) -> String {
    let output = std::process::Command::new("git")
        .args(args)
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}
