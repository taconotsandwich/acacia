//! Real Cargo builds of a small engine fixture through selected directories.

use super::*;
use std::{
    io::{BufRead, BufReader},
    process::{Child, Stdio},
    sync::mpsc,
};

const GATE: &str = "ACACIA_SHARED_BUILD_GATE";
const BLOCKED: &str = "Blocking waiting for file lock on build directory";
const PATIENCE: Duration = Duration::from_secs(120);

/// An engine crate whose build script records each run and then waits for
/// the test to open its gate, and two projects that depend on it.
struct Fixture {
    root: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let engine = root.path().join("engine");
        std::fs::create_dir(&engine).unwrap();
        std::fs::write(
            engine.join("Cargo.toml"),
            "[package]\nname = 'shared-engine'\nversion = '0.0.0'\nedition = '2021'\n\
             [lib]\npath = 'lib.rs'\n",
        )
        .unwrap();
        std::fs::write(engine.join("lib.rs"), "pub fn value() -> u32 { 7 }\n").unwrap();
        std::fs::write(
            engine.join("build.rs"),
            format!(
                r#"use std::{{io::Write, path::PathBuf, time::{{Duration, Instant}}}};
fn main() {{
    println!("cargo:rerun-if-changed=build.rs");
    let gate = PathBuf::from(std::env::var_os("{GATE}").unwrap());
    std::fs::OpenOptions::new().create(true).append(true).open(gate.join("runs"))
        .unwrap().write_all(b"run\n").unwrap();
    let deadline = Instant::now() + Duration::from_secs({});
    while !gate.join("open").exists() {{
        assert!(Instant::now() < deadline, "the test never opened the gate");
        std::thread::sleep(Duration::from_millis(10));
    }}
}}
"#,
                PATIENCE.as_secs()
            ),
        )
        .unwrap();
        for name in ["first", "second"] {
            let project = root.path().join(name);
            std::fs::create_dir(&project).unwrap();
            std::fs::write(
                project.join("Cargo.toml"),
                format!(
                    "[package]\nname = '{name}'\nversion = '0.0.0'\nedition = '2021'\n\
                     [workspace]\n[dependencies]\nshared-engine = {{ path = '../engine' }}\n\
                     [[bin]]\nname = '{name}'\npath = 'main.rs'\n"
                ),
            )
            .unwrap();
            std::fs::write(
                project.join("main.rs"),
                "fn main() { println!(\"{}\", shared_engine::value()); }\n",
            )
            .unwrap();
        }
        std::fs::create_dir(root.path().join("gate")).unwrap();
        Self { root }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    fn open_gate(&self) {
        std::fs::write(self.path("gate/open"), "").unwrap();
    }

    fn runs(&self) -> usize {
        std::fs::read_to_string(self.path("gate/runs"))
            .map(|runs| runs.lines().count())
            .unwrap_or(0)
    }

    fn build(&self, project: &str, build_dir: &SharedBuildDir) -> Build {
        let project = self.path(project);
        let mut command = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
        command
            .args(["build", "--offline", "--manifest-path"])
            .arg(project.join("Cargo.toml"))
            .arg("--target-dir")
            .arg(project.join("target"))
            .current_dir(&project)
            .env("CARGO_BUILD_BUILD_DIR", build_dir.path())
            .env("CARGO_TERM_COLOR", "never")
            .env(GATE, self.path("gate"))
            .env_remove("CARGO_BUILD_TARGET")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        acacia_engine_identity::toolchain::configure(
            &mut command,
            &EngineSource::editor_root().unwrap(),
        )
        .unwrap();
        let mut child = command.spawn().unwrap();
        let stderr = child.stderr.take().unwrap();
        let (sender, lines) = mpsc::channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        Build {
            child,
            lines,
            seen: Vec::new(),
        }
    }

    fn output(&self, project: &str) -> String {
        let binary = self
            .path(project)
            .join("target/debug")
            .join(format!("{project}{}", std::env::consts::EXE_SUFFIX));
        let output = Command::new(binary).output().unwrap();
        assert!(output.status.success());
        String::from_utf8(output.stdout).unwrap()
    }
}

/// A running Cargo build, killed if the test fails before it finishes.
struct Build {
    child: Child,
    lines: mpsc::Receiver<String>,
    seen: Vec<String>,
}

impl Build {
    /// Wait until Cargo reports `text` on stderr.
    fn reports(&mut self, text: &str) -> bool {
        let deadline = Instant::now() + PATIENCE;
        while let Some(left) = deadline.checked_duration_since(Instant::now()) {
            let Ok(line) = self.lines.recv_timeout(left) else {
                return false;
            };
            let found = line.contains(text);
            self.seen.push(line);
            if found {
                return true;
            }
        }
        false
    }

    fn stderr(&self) -> String {
        self.seen.join("\n")
    }

    fn finish(mut self) {
        let status = self.child.wait().unwrap();
        let rest = self.lines.iter().collect::<Vec<_>>();
        self.seen.extend(rest);
        assert!(status.success(), "{}", self.stderr());
    }
}

impl Drop for Build {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

fn wait_until(description: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !done() {
        assert!(Instant::now() < deadline, "{description}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn concurrent_builds_take_turns_in_one_build_directory() {
    let fixture = Fixture::new();
    let cache = fixture.path("cache");
    let first_dir = select(&cache, &key_of('1'), None, &|| false).unwrap();
    let second_dir = select(&cache, &key_of('1'), None, &|| false).unwrap();
    assert_eq!(first_dir.path(), second_dir.path());

    let first = fixture.build("first", &first_dir);
    wait_until("the first build never ran the engine build script", || {
        fixture.runs() == 1
    });
    let mut second = fixture.build("second", &second_dir);
    assert!(
        second.reports(BLOCKED),
        "the second build must wait for the first:\n{}",
        second.stderr()
    );
    assert_eq!(
        fixture.runs(),
        1,
        "no build script may run while the first holds the directory"
    );
    fixture.open_gate();
    first.finish();
    second.finish();

    assert_eq!(
        fixture.runs(),
        1,
        "the second build must reuse the engine units the first one built"
    );
    assert_eq!(fixture.output("first"), "7\n");
    assert_eq!(fixture.output("second"), "7\n");
}
