use std::{
    fs,
    os::unix::fs::symlink,
    path::Path,
    process::{Command, Output},
};

/// A workspace holding a copy of the script, which checks paths relative to
/// the folder two levels above its own.
struct Workspace {
    dir: tempfile::TempDir,
}

impl Workspace {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join(".config/just/require-produced");
        fs::create_dir_all(script.parent().unwrap()).unwrap();
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.config/just/require-produced"),
            &script,
        )
        .unwrap();
        fs::create_dir(dir.path().join("out")).unwrap();
        fs::write(dir.path().join("out/good"), "built").unwrap();
        Self { dir }
    }

    fn path(&self, relative: &str) -> std::path::PathBuf {
        self.dir.path().join(relative)
    }

    fn run(&self, args: &[&str]) -> Output {
        Command::new("/bin/bash")
            .arg(self.path(".config/just/require-produced"))
            .args(args)
            .current_dir("/")
            .output()
            .unwrap()
    }
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn accepts_nonempty_files_reached_without_a_link() {
    let workspace = Workspace::new();
    fs::write(workspace.path("out/second"), "built").unwrap();
    let output = workspace.run(&["out/good", "out/second"]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stderr(&output), "");
}

#[test]
fn rejects_a_call_without_paths() {
    let output = Workspace::new().run(&[]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(
        stderr(&output),
        "usage: .config/just/require-produced <path>...\n"
    );
}

#[test]
fn names_every_artifact_that_was_not_produced() {
    let workspace = Workspace::new();
    fs::write(workspace.path("out/empty"), "").unwrap();
    fs::create_dir(workspace.path("out/folder")).unwrap();
    let output = workspace.run(&["out/missing", "out/good", "out/empty", "out/folder"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        stderr(&output),
        "declared artifact was not produced: out/missing does not exist\n\
         declared artifact was not produced: out/empty is empty\n\
         declared artifact was not produced: out/folder is not a file\n"
    );
}

#[test]
fn rejects_a_path_through_a_symbolic_link() {
    let workspace = Workspace::new();
    symlink(workspace.path("out/good"), workspace.path("out/link")).unwrap();
    symlink(workspace.path("out"), workspace.path("linked")).unwrap();
    let output = workspace.run(&["out/link", "linked/good"]);
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(
        stderr(&output),
        "declared artifact was not produced: out/link passes through the symbolic link out/link\n\
         declared artifact was not produced: linked/good passes through the symbolic link linked\n"
    );
}

#[test]
fn rejects_paths_that_are_not_canonical_and_workspace_relative() {
    let workspace = Workspace::new();
    for path in [
        "",
        "/etc/hosts",
        "../out/good",
        "./out/good",
        "out//good",
        "out/good/",
        "out/./good",
        "out/..",
    ] {
        let output = workspace.run(&[path]);
        assert_eq!(output.status.code(), Some(1), "{path:?}");
        assert_eq!(
            stderr(&output),
            format!(
                "declared artifact was not produced: {path} must be a nonempty, canonical, workspace-relative path\n"
            ),
            "{path:?}"
        );
    }
}
