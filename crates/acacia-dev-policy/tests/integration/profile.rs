use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

/// A workspace holding a copy of the profile runner, which keeps its records
/// under the target folder two levels above its own.
struct Workspace {
    dir: tempfile::TempDir,
}

impl Workspace {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let runner = dir.path().join(".config/just/profile");
        fs::create_dir_all(runner.parent().unwrap()).unwrap();
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.config/just/profile"),
            &runner,
        )
        .unwrap();
        Self { dir }
    }

    fn path(&self, relative: &str) -> PathBuf {
        self.dir.path().join(relative)
    }

    fn script(&self, body: &str) -> PathBuf {
        let script = self.path("recipe");
        fs::write(&script, format!("#!/bin/sh\n{body}")).unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        script
    }

    fn command(&self, script: &Path, args: &[&str]) -> Command {
        let mut command = Command::new("/bin/bash");
        command
            .arg(self.path(".config/just/profile"))
            .arg("demo")
            .arg(script)
            .args(args)
            .env("ACACIA_PROFILE_INTERVAL", "0.2")
            .env_remove("CARGO_TARGET_DIR")
            .env_remove("ACACIA_PROFILE")
            .stdin(Stdio::null());
        command
    }

    fn run(&self, script: &Path, args: &[&str]) -> Output {
        self.command(script, args).output().unwrap()
    }

    /// The one profile folder a run left.
    fn profile(&self) -> PathBuf {
        let mut folders = fs::read_dir(self.path("target/acacia-dev/profile"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect::<Vec<_>>();
        assert_eq!(folders.len(), 1, "{folders:?}");
        folders.pop().unwrap()
    }
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// The seconds of CPU time the summary says it sampled from server compiles.
fn sampled_compile_seconds(summary: &str) -> f64 {
    let line = summary
        .lines()
        .find(|line| line.starts_with("profile: CPU "))
        .unwrap_or_else(|| panic!("no CPU line:\n{summary}"));
    let (_, rest) = line.rsplit_once("), ").unwrap();
    rest.split_once("s of it sampled from sccache server compiles")
        .unwrap_or_else(|| panic!("{line}"))
        .0
        .parse()
        .unwrap()
}

#[test]
fn runs_the_script_without_profile_and_keeps_its_status() {
    let workspace = Workspace::new();
    // The script outlives two samples whatever a sample costs on a loaded
    // host, so the rows checked below exist by the time it exits.
    let script = workspace.script(
        r#"printf '%s\n' "$@" > "${0%/*}/args"
printf '%s\n' "$ACACIA_PROFILE" > "${0%/*}/environment"
until [ "$(grep -c '' "$ACACIA_PROFILE/samples.tsv")" -ge 2 ]; do sleep 0.01; done
exit 3
"#,
    );
    let output = workspace.run(&script, &["first", "--profile", "second words"]);
    assert_eq!(output.status.code(), Some(3), "{}", stderr(&output));
    assert_eq!(
        fs::read_to_string(workspace.path("args")).unwrap(),
        "first\nsecond words\n"
    );

    let profile = workspace.profile();
    let name = profile.file_name().unwrap().to_str().unwrap().to_owned();
    assert!(name.contains("-demo-"), "{name}");
    let environment = fs::read_to_string(workspace.path("environment")).unwrap();
    assert_eq!(
        Path::new(environment.trim_end()),
        fs::canonicalize(&profile).unwrap().as_path()
    );

    let samples = fs::read_to_string(profile.join("samples.tsv")).unwrap();
    let rows = samples
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>())
        .collect::<Vec<_>>();
    assert!(rows.len() >= 2, "{samples}");
    for row in &rows {
        assert_eq!(row.len(), 8, "{samples}");
        assert!(row[1].parse::<u64>().unwrap() > 0, "{samples}");
        assert!(row[3].parse::<u64>().unwrap() > 0, "{samples}");
        if cfg!(target_os = "macos") {
            assert!(row[6].parse::<u64>().unwrap() <= 100, "{samples}");
            row[7].parse::<u64>().unwrap();
        }
    }

    let summary = fs::read_to_string(profile.join("summary.txt")).unwrap();
    assert_eq!(stderr(&output), summary);
    for field in [
        "profile: demo, ",
        "s wall, exit 3\n",
        "profile: CPU ",
        "profile: memory peak ",
        " RSS; host in use peak ",
        "profile: disk peak ",
        "profile: load average peak ",
        "profile: GPU ",
        &format!(
            "files in {}\n",
            fs::canonicalize(&profile).unwrap().display()
        ),
    ] {
        assert!(
            summary.contains(field),
            "{field:?} missing from:\n{summary}"
        );
    }
    for leftover in [".ps", ".cpu", ".peaks", ".times"] {
        assert!(!profile.join(leftover).exists(), "{leftover} left behind");
    }
}

#[test]
fn counts_server_compiles_of_units_a_client_in_the_run_asked_for_toward_its_step() {
    for (unit, counted) in [
        ("-C metadata=a1 --out-dir /lane/deps", true),
        ("-C metadata=b2 --out-dir /lane/deps", false),
    ] {
        let workspace = Workspace::new();
        // The snapshot puts a client below the step's worker and a compiler
        // below an unrelated server. Its two CPU seconds are independent of
        // host load; only the unit on its command line ties it to the client.
        fs::create_dir(workspace.path("bin")).unwrap();
        let ps = workspace.path("bin/ps");
        fs::write(
            &ps,
            format!(
                r#"#!/bin/sh
while ! read -r worker step < "$ACACIA_PROFILE/workers"; do sleep 0.01; done
read -r runner < "$ACACIA_PROFILE/runner"
printf '%s\n' \
    "$runner 1 1 00:00 /bin/bash profile" \
    "$worker $runner 1 00:00 /bin/sh recipe" \
    "900000001 $worker 1 00:00 sccache rustc --crate-name demo -C metadata=a1 --out-dir /lane/deps" \
    "900000002 1 1 00:00 sccache --server" \
    "900000003 900000002 1 00:02 rustc --crate-name demo {unit}"
"#
            ),
        )
        .unwrap();
        fs::set_permissions(ps, fs::Permissions::from_mode(0o755)).unwrap();
        let script = workspace.script(
            r#"printf '%s\n' "$PPID" > "$ACACIA_PROFILE/runner"
printf '%s\t%s\n' "$$" demo.step >> "$ACACIA_PROFILE/workers"
printf '%s\t%s\t%s\n' demo.step 3 0.00 >> "$ACACIA_PROFILE/step-cpu"
while ! grep -q '^demo[.]step' "$ACACIA_PROFILE/.peaks"; do sleep 0.01; done
"#,
        );
        let output = workspace
            .command(&script, &[])
            .env(
                "PATH",
                format!(
                    "{}:{}",
                    workspace.path("bin").display(),
                    std::env::var("PATH").unwrap()
                ),
            )
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        let compiled = sampled_compile_seconds(&stderr(&output));
        let steps = fs::read_to_string(workspace.profile().join("steps.tsv")).unwrap();
        let [step, _, step_cpu, ..] = steps.trim_end().split('\t').collect::<Vec<_>>()[..] else {
            panic!("{steps}");
        };
        assert_eq!(step, "demo.step", "{steps}");
        let step_cpu = step_cpu.parse::<f64>().unwrap();
        if counted {
            assert_eq!(compiled, 2.0, "{}", stderr(&output));
            assert_eq!(step_cpu, 2.0, "{steps}");
        } else {
            assert_eq!(compiled, 0.0, "{}", stderr(&output));
            assert_eq!(step_cpu, 0.0, "{steps}");
        }
    }
}

#[test]
fn rejects_a_call_without_a_script() {
    let workspace = Workspace::new();
    let output = Command::new("/bin/bash")
        .arg(workspace.path(".config/just/profile"))
        .arg("demo")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(
        stderr(&output),
        "profile: usage: profile <recipe> <script> [argument...]\n"
    );
}
