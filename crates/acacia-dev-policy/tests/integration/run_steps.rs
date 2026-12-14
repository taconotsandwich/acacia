mod adapter;
mod admission;
mod android_ndk;
mod catalog;
mod compile;
mod engine_profile;
mod environment;
mod filters;
mod folders;
mod groups;
mod jobs;
mod lock;
mod profile;
mod setup;
mod steps_json;
mod stopping;

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    thread,
    time::{Duration, Instant},
};

use serde_json::{Value, json};

/// A copy of tests/fixtures/run_steps, whose steps leave what they did in its
/// state folder.
struct Catalog {
    dir: tempfile::TempDir,
}

impl Catalog {
    fn new() -> Self {
        let dir = tempfile::Builder::new().prefix("run steps ").tempdir().unwrap();
        copy(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/run_steps"),
            dir.path(),
        );
        fs::create_dir(dir.path().join("state")).unwrap();
        environment::install_checker(dir.path());
        Self { dir }
    }

    /// The catalog's folder the way the runner names it, symlinks resolved.
    fn root(&self) -> PathBuf {
        fs::canonicalize(self.dir.path()).unwrap()
    }

    fn state(&self, name: &str) -> Option<String> {
        fs::read_to_string(self.dir.path().join("state").join(name)).ok()
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = runner(&self.dir.path().join("justfile"), args);
        command
            .env("RUN_STEPS_STATE", self.dir.path().join("state"))
            .env_remove("RUN_STEPS_GONE")
            .env_remove("RUN_STEPS_UNMET")
            .env("RUN_STEPS_CHECKER", self.dir.path().join("checker"))
            .env(
                "PATH",
                format!(
                    "{}:{}",
                    self.dir.path().join("preflight-bin").display(),
                    std::env::var("PATH").unwrap()
                ),
            );
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }
}

fn runner(justfile: &Path, args: &[&str]) -> Command {
    let mut command = Command::new("/bin/bash");
    command
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.config/just/run-steps"))
        .arg(justfile)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env_remove("ACACIA_CHECK_JOBS")
        .env_remove("ACACIA_ENGINE_PROFILE");
    command
}

fn copy(from: &Path, to: &Path) {
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            fs::create_dir(&target).unwrap();
            copy(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn alive(pid: &str) -> bool {
    Command::new("kill")
        .args(["-0", pid])
        .stderr(Stdio::null())
        .status()
        .unwrap()
        .success()
}

fn terminate(pid: u32) {
    let status = Command::new("kill").args(["-TERM", &pid.to_string()]).status().unwrap();
    assert!(status.success(), "kill -TERM {pid}: {status}");
}

#[track_caller]
fn assert_exit(output: &Output, code: i32) {
    assert_eq!(
        output.status.code(),
        Some(code),
        "stdout:\n{}stderr:\n{}",
        stdout(output),
        stderr(output)
    );
}

/// The line the runner printed when the step finished.
#[track_caller]
fn finished(output: &Output, id: &str) -> String {
    let stdout = stdout(output);
    stdout
        .lines()
        .find(|line| line.split_whitespace().nth(1) == Some(id))
        .unwrap_or_else(|| panic!("{id} did not finish:\n{stdout}\n{}", stderr(output)))
        .to_string()
}

/// Checks a step's outcome and, unless it passed, the start of its reason.
#[track_caller]
fn assert_step(output: &Output, id: &str, outcome: &str, reason: &str) {
    let line = finished(output, id);
    assert_eq!(line.split_whitespace().next(), Some(outcome), "{line}");
    if outcome == "passed" {
        assert_eq!(line.split_whitespace().count(), 3, "{line}");
    } else {
        assert!(line.contains(&format!(" ({reason}")), "{line}");
    }
}

/// The ids of the steps in the order the runner finished them.
fn ran(output: &Output) -> Vec<String> {
    stdout(output)
        .lines()
        .filter(|line| !line.starts_with("run-steps:"))
        .filter_map(|line| line.split_whitespace().nth(1))
        .map(str::to_string)
        .collect()
}

#[test]
fn check_runs_each_step_with_a_token_and_fails_the_tier_on_a_failure() {
    let catalog = Catalog::new();
    let child = catalog.command(&["check", "basic"]).spawn().unwrap();
    let pid = child.id();
    let output = child.wait_with_output().unwrap();
    assert_exit(&output, 1);
    assert_step(&output, "basic.pass", "passed", "");
    assert_step(&output, "basic.fail", "failed", "exit 3)");

    let stdout = stdout(&output);
    let logs = catalog.root().join("target/acacia-dev/run-steps");
    let header = format!("run-steps: tier basic, 2 steps, logs in {}/", logs.display());
    assert!(stdout.contains(&header), "{stdout}");
    assert!(
        stdout.ends_with(
            "run-steps: 1 passed, 1 failed, 0 timed out, 0 unavailable, 0 not run, \
             0 left out for other hosts\n"
        ),
        "{stdout}"
    );
    let line = finished(&output, "basic.fail");
    let (_, log) = line.split_once(" /").unwrap();
    let (log, _) = log.rsplit_once(" (").unwrap();
    let log = fs::read_to_string(format!("/{log}")).unwrap();
    assert!(log.starts_with("failing\n"), "{log}");
    assert!(log.ends_with("run-steps: failed (exit 3)\n"), "{log}");

    let token = catalog.state("token").unwrap();
    let run = token
        .trim_end()
        .strip_prefix(&format!("acacia-verify-{pid}-1-"))
        .unwrap_or_else(|| panic!("token {token:?} does not name runner {pid}"));
    assert!(
        !run.is_empty() && run.bytes().all(|byte| byte.is_ascii_digit()),
        "{token:?}"
    );
}

#[test]
fn an_unavailable_step_fails_the_run_unless_the_step_is_optional() {
    let catalog = Catalog::new();
    let gap = catalog.run(&["check", "gap"]);
    assert_exit(&gap, 1);
    assert_step(&gap, "gap.missing", "unavailable", "no display)");

    let all = catalog.run(&["check", "all"]);
    assert_exit(&all, 1);
    assert_step(&all, "basic.pass", "passed", "");
    assert_step(&all, "gap.missing", "unavailable", "no display)");

    let optional = catalog.run(&["check", "gap-optional"]);
    assert_exit(&optional, 0);
    assert_step(&optional, "gap.optional", "unavailable", "no display)");

    let gaps = catalog.run(&["check", "gap", "gap-optional", "--keep-going"]);
    assert_exit(&gaps, 1);
    assert_eq!(ran(&gaps), ["gap.missing", "gap.optional"]);

    let with_all = catalog.run(&["check", "gap", "all"]);
    assert_exit(&with_all, 1);
    assert_eq!(ran(&with_all), ["basic.pass", "gap.missing"]);
}

#[test]
fn several_tiers_select_the_steps_of_any_of_them_once_in_catalog_order() {
    let catalog = Catalog::new();
    let output = catalog.run(&["check", "all", "basic", "--keep-going"]);
    assert_exit(&output, 1);
    assert_eq!(ran(&output), ["basic.pass", "basic.fail", "gap.missing"]);
    let header = stdout(&output);
    assert!(
        header.contains("run-steps: tiers all, basic, 3 steps, logs in "),
        "{header}"
    );
    assert_step(&output, "basic.fail", "failed", "exit 3)");
    assert_step(&output, "gap.missing", "unavailable", "no display)");

    let plan = catalog.run(&["plan", "basic", "all", "basic"]);
    assert_exit(&plan, 0);
    assert_eq!(
        stdout(&plan),
        "tiers basic, all: 3 steps\n\
         basic.pass  Passes and keeps its token  (timeout 30s)\n\
         basic.fail  Fails with exit 3  (timeout 30s)\n\
         gap.missing  Needs a display this host lacks  (timeout 30s)\n"
    );
}

#[test]
fn a_skipped_tier_keeps_the_steps_it_shares() {
    let catalog = Catalog::new();
    let plan = catalog.run(&["plan", "basic", "--skip-tier", "all"]);
    assert_exit(&plan, 0);
    assert_eq!(
        stdout(&plan),
        "tier basic: 1 step\n\
         basic.fail  Fails with exit 3  (timeout 30s)\n"
    );

    // Every step of `all` belongs to a skipped tier, so its run has none.
    let covered = catalog.run(&["plan", "all", "--skip-tier", "basic", "--skip-tier=gap"]);
    assert_exit(&covered, 0);
    assert_eq!(stdout(&covered), "tier all: 0 steps\n");
    let ran_none = catalog.run(&["check", "all", "--skip-tier", "basic", "--skip-tier=gap"]);
    assert_exit(&ran_none, 0);
    assert!(ran(&ran_none).is_empty());

    let unknown = catalog.run(&["plan", "basic", "--skip-tier", "nope"]);
    assert_exit(&unknown, 2);
    assert!(stderr(&unknown).contains("unknown tier `nope`"), "{}", stderr(&unknown));
}

#[test]
fn a_step_past_its_timeout_is_stopped_with_its_whole_process_group() {
    let catalog = Catalog::new();
    let output = catalog.run(&["check", "slow"]);
    assert_exit(&output, 1);
    assert_step(&output, "slow.sleep", "timed-out", "outlived the 2s timeout)");
    for name in ["shell.pid", "child.pid"] {
        let pid = catalog
            .state(name)
            .unwrap_or_else(|| panic!("the step wrote no {name}"));
        assert!(!alive(pid.trim()), "{name} {pid} outlived the runner");
    }
}

#[test]
fn timeout_replaces_each_step_timeout_for_the_run() {
    let catalog = Catalog::new();
    let output = catalog.run(&["check", "slow", "--timeout", "1"]);
    assert_exit(&output, 1);
    assert_step(&output, "slow.sleep", "timed-out", "outlived the 1s timeout)");
    assert_exit(&catalog.run(&["check", "slow", "--timeout", "01"]), 2);
}

#[test]
fn a_step_without_a_timeout_waits_for_completion() {
    let catalog = Catalog::new();
    let plan = catalog.run(&["plan", "unlimited"]);
    assert_exit(&plan, 0);
    assert!(stdout(&plan).contains("(no timeout; probe ready)"));
    let started = Instant::now();
    let output = catalog.run(&["check", "unlimited"]);
    assert_exit(&output, 0);
    assert_step(&output, "unlimited.finish", "passed", "");
    assert!(started.elapsed() >= Duration::from_secs(3));
    assert_eq!(catalog.state("unlimited").as_deref(), Some("finished\n"));
}

#[test]
fn a_test_runner_step_that_runs_no_test_or_skips_a_dotnet_test_fails() {
    let catalog = Catalog::new();
    let output = catalog.run(&["check", "empty", "--keep-going"]);
    assert_exit(&output, 1);
    for id in ["empty.libtest-none", "empty.nextest-none", "empty.dotnet-none"] {
        assert_step(&output, id, "failed", "ran 0 tests)");
    }
    for id in [
        "empty.libtest-some",
        "empty.nextest-some",
        "empty.dotnet-total",
        "empty.dotnet-some",
    ] {
        assert_step(&output, id, "passed", "");
    }
    for id in ["empty.dotnet-skipped", "empty.dotnet-skipped-minimal"] {
        assert_step(&output, id, "failed", "1 of 2 tests did not pass)");
    }
}

#[test]
fn keep_going_runs_the_steps_after_a_failure() {
    let catalog = Catalog::new();
    let stopped = catalog.run(&["check", "keep"]);
    assert_exit(&stopped, 1);
    assert_step(&stopped, "keep.first", "failed", "exit 1)");
    assert_eq!(ran(&stopped), ["keep.first"]);
    assert!(
        stdout(&stopped).ends_with(", 1 not run, 0 left out for other hosts\n"),
        "{}",
        stdout(&stopped)
    );
    assert_eq!(catalog.state("second"), None);

    let logs = catalog.root().join("logs");
    let kept = catalog.run(&["check", "keep", "--keep-going", "--log-dir", logs.to_str().unwrap()]);
    assert_exit(&kept, 1);
    assert_step(&kept, "keep.first", "failed", "exit 1)");
    let log = format!(" {}/keep.first.log (", logs.display());
    assert!(finished(&kept, "keep.first").contains(&log), "{}", stdout(&kept));
    assert_step(&kept, "keep.second", "passed", "");
    assert_eq!(catalog.state("second").as_deref(), Some(""));
    let steps_json: Value = serde_json::from_str(&fs::read_to_string(logs.join("steps.json")).unwrap()).unwrap();
    assert_eq!(steps_json["summary"]["passed"], 1);
    assert_eq!(steps_json["summary"]["failed"], 1);
    assert_eq!(steps_json["summary"]["not_run"], 0);
    assert_eq!(steps_json["steps"][0]["outcome"], "failed");
    assert_eq!(steps_json["steps"][0]["exit_code"], 1);
    assert_eq!(steps_json["steps"][1]["outcome"], "passed");
    assert_eq!(steps_json["steps"][1]["exit_code"], 0);
}

#[test]
fn producers_run_first_and_once() {
    let catalog = Catalog::new();
    let output = catalog.run(&["check", "deps"]);
    assert_exit(&output, 0);
    assert_eq!(
        ran(&output),
        ["deps.producer", "deps.consumer", "deps.second", "deps.other"]
    );
    let nested = catalog.root().join("nested");
    assert_eq!(
        catalog.state("runs").unwrap(),
        format!("producer\nconsumer {}\nsecond\nother\n", nested.display())
    );
}

#[test]
fn only_selects_steps_by_id_together_with_their_producers() {
    let catalog = Catalog::new();
    let output = catalog.run(&["check", "deps", "--only", "CONSUMER"]);
    assert_exit(&output, 0);
    assert_eq!(ran(&output), ["deps.producer", "deps.consumer"]);
    let nested = catalog.root().join("nested");
    assert_eq!(
        catalog.state("runs").unwrap(),
        format!("producer\nconsumer {}\n", nested.display())
    );

    let union = catalog.run(&["plan", "deps", "--only=consumer", "--only", "other"]);
    assert_exit(&union, 0);
    let ids = stdout(&union)
        .lines()
        .skip(1)
        .filter_map(|line| line.split_whitespace().next())
        .map(str::to_string)
        .collect::<Vec<_>>();
    assert_eq!(ids, ["deps.producer", "deps.consumer", "deps.other"]);
}

#[test]
fn a_consumer_does_not_run_when_its_producer_fails() {
    let catalog = Catalog::new();
    let output = catalog.run(&["check", "blocked", "--keep-going"]);
    assert_exit(&output, 1);
    assert_step(&output, "blocked.producer", "failed", "exit 4)");
    assert_step(
        &output,
        "blocked.consumer",
        "failed",
        "producer `blocked.producer` did not pass)",
    );
    assert_eq!(catalog.state("consumer"), None);
}

#[test]
fn host_gates_and_probes_decide_whether_a_step_can_run_here() {
    let catalog = Catalog::new();
    let output = catalog.run(&["check", "gates", "--keep-going"]);
    assert_exit(&output, 1);
    // The net gate holds on Linux x86_64 only, so macOS leaves its step out.
    let (here, elsewhere, gate, net_here) = if cfg!(target_os = "macos") {
        ("gates.macos", "gates.linux", "linux", false)
    } else {
        ("gates.linux", "gates.macos", "macos", true)
    };
    assert_step(&output, here, "passed", "");
    assert_step(&output, "gates.per-host", "passed", "");
    assert_step(&output, "gates.any-dev-only-host", "passed", "");
    assert_step(&output, "gates.web", "passed", "");
    assert_step(&output, "gates.no-std", "passed", "");
    if net_here {
        assert_step(&output, "gates.net", "passed", "");
    }
    let ran = ran(&output);
    assert!(!ran.iter().any(|id| id == elsewhere || id == "gates.both"), "{ran:?}");
    let (passed, left_out, net_left_out) = if net_here {
        (7, 2, "")
    } else {
        (6, 3, "gates.net  (host net)\n")
    };
    assert!(
        stdout(&output).ends_with(&format!(
            "run-steps: {passed} passed, 1 failed, 0 timed out, 1 unavailable, 0 not run, \
             {left_out} left out for other hosts\n"
        )),
        "{}",
        stdout(&output)
    );
    assert_step(&output, "gates.ready", "passed", "");
    assert_step(
        &output,
        "gates.missing",
        "unavailable",
        "probe `missing`: no widget attached)",
    );
    assert_eq!(catalog.state("missing"), None);
    assert_step(
        &output,
        "gates.broken",
        "failed",
        "probe `broken` failed with exit 3: widget driver crashed)",
    );

    let plan = catalog.run(&["plan", "gates"]);
    assert_exit(&plan, 0);
    assert!(
        stdout(&plan).ends_with(&format!(
            "left out for other hosts: {left_out} steps\n\
             {elsewhere}  (host {gate})\n\
             {net_left_out}gates.both  (after {elsewhere})\n"
        )),
        "{}",
        stdout(&plan)
    );

    // The step here runs only as the producer of gates.both, so it is not run.
    let nowhere = catalog.run(&["check", "gates", "--only", "both"]);
    assert_exit(&nowhere, 2);
    let error = stderr(&nowhere);
    assert!(
        error.starts_with("run-steps: no selected step runs on ")
            && error.ends_with(&format!("; they need host {gate}\n")),
        "{error}"
    );
}

#[test]
fn steps_sharing_a_probe_run_it_once_and_keep_its_result() {
    let catalog = Catalog::new();
    let logs = catalog.root().join("logs");
    let output = catalog.run(&["check", "probes", "--keep-going", "--log-dir", logs.to_str().unwrap()]);
    assert_exit(&output, 1);
    assert_step(&output, "probes.first", "passed", "");
    assert_step(&output, "probes.second", "passed", "");
    for id in ["probes.absent-first", "probes.absent-second"] {
        assert_step(&output, id, "unavailable", "probe `absent`: no gadget attached)");
    }
    assert_eq!(catalog.state("counted").as_deref(), Some("run\n"));
    assert_eq!(catalog.state("absent").as_deref(), Some("run\n"));
    let log = |id: &str| fs::read_to_string(logs.join(format!("{id}.log"))).unwrap();
    assert!(!log("probes.first").contains("kept from this run"));
    assert!(log("probes.second").contains("run-steps: probe::counted, kept from this run: exit 0: widget found\n"));
    assert!(
        log("probes.absent-second")
            .contains("run-steps: probe::absent, kept from this run: exit 77: no gadget attached\n")
    );
}

#[test]
fn rows_run_their_command_in_the_catalog_folder_with_their_environment() {
    let catalog = Catalog::new();
    let output = catalog
        .command(&["check", "rows"])
        .env("RUN_STEPS_GONE", "present")
        .output()
        .unwrap();
    assert_exit(&output, 0);
    assert_eq!(ran(&output), ["rows.env", "rows.after"]);
    let row = catalog.state("row").unwrap();
    assert_eq!(row, format!("two words|unset|{}\n", catalog.root().display()));
    assert_eq!(catalog.state("after"), Some(row));
}

#[test]
fn plan_lists_the_selected_steps_in_the_order_they_run() {
    let catalog = Catalog::new();
    let output = catalog.run(&["plan", "deps"]);
    assert_exit(&output, 0);
    assert_eq!(
        stdout(&output),
        "tier deps: 4 steps\n\
         deps.producer  Builds what the consumers read  (timeout 30s)\n\
         deps.consumer  Reads the producer's output  (timeout 30s; after deps.producer)\n\
         deps.second  Reads it too  (timeout 30s; after deps.producer)\n\
         deps.other  Needs nothing  (timeout 30s)\n"
    );

    let gates = catalog.run(&["plan", "gates", "--only", "missing"]);
    assert_exit(&gates, 0);
    assert_eq!(
        stdout(&gates),
        "tier gates: 1 step\n\
         gates.missing  Lacks its widget  (timeout 30s; probe ready,missing)\n"
    );

    let json = catalog.run(&["plan", "rows", "--json"]);
    assert_exit(&json, 0);
    let plan: Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(plan["tiers"], json!(["rows"]));
    assert_eq!(plan["only"], json!([]));
    assert_eq!(plan["left_out"], json!([]));
    let steps = plan["steps"].as_array().unwrap();
    let ids = steps.iter().map(|step| &step["id"]).collect::<Vec<_>>();
    assert_eq!(ids, ["rows.env", "rows.after"]);
    assert_eq!(steps[0]["name"], "Row with its own environment");
    assert_eq!(steps[0]["command"][0], "sh");
    assert_eq!(steps[0]["timeout"], 0);
    assert_eq!(steps[0]["env"], json!({ "ROW_VALUE": "two words" }));
    assert_eq!(steps[0]["unset"], json!(["RUN_STEPS_GONE"]));
    assert_eq!(steps[1]["after"], json!(["rows.env"]));
}

#[test]
fn a_signal_stops_the_running_step_and_then_the_runner() {
    let catalog = Catalog::new();
    let child = catalog.command(&["check", "signal"]).spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while catalog.state("signal.pid").is_none() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(50));
    }
    terminate(child.id());
    let output = child.wait_with_output().unwrap();
    let pid = catalog
        .state("signal.pid")
        .unwrap_or_else(|| panic!("the step never started:\n{}", stderr(&output)));
    assert_exit(&output, 143);
    assert_step(&output, "signal.wait", "failed", "interrupted)");
    assert!(!alive(pid.trim()), "{pid} outlived the runner");
}
