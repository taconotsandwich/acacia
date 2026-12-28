use std::{
    collections::BTreeMap,
    fs,
    path::Path,
    process::{Command, Output},
    time::{Duration, Instant},
};

use acacia_build::{BuildProfile, PlatformError, TargetPlatform};
use acacia_editor_protocol::jobs::JobStatus;

use super::cli_support::{JOB_RECORDS, acacia_bin, recorded_job, sha256_hex};

const CLI_TIMEOUT: Duration = Duration::from_secs(60);

const BASE_CARGO_TOML: &str = "\
[package]\n\
name = \"c11-platform-probe\"\n\
version = \"0.1.0\"\n\
edition = \"2024\"\n\
\n\
[workspace]\n\
\n\
[profile.dev]\n\
panic = \"abort\"\n\
\n\
[profile.release]\n\
panic = \"abort\"\n";

const BASE_ACACIA_TOML: &str = "\
[project]\n\
name = \"c11-platform-probe\"\n\
version = \"0.1.0\"\n\
\n\
[engine]\n\
version = \"0.1.0\"\n\
\n\
[engine.packages]\n\
enabled = [\"acacia-platform-android\", \"acacia-platform-web\"]\n\
\n\
[build]\n\
startup_world = \"assets/worlds/main.acacia\"\n";

const HOST_PROFILES_TOML: &str = "\n\
[build.host]\n\
\n\
[build.host.a]\n\
kind = \"no-std\"\n\
\n\
[build.host.b]\n\
kind = \"no-std\"\n";

#[derive(Clone, Copy)]
enum HostTweak {
    None,
    AppendReservedStd,
    NonBareTripleOnA,
    UnwindRelease,
    StdWithHeapBytesOnA,
}

fn write_base_project(project_dir: &Path, include_host_profiles: bool) {
    fs::create_dir_all(project_dir.join("assets/worlds")).expect("create assets/worlds");
    fs::create_dir_all(project_dir.join("web")).expect("create web");
    let manifest = if include_host_profiles {
        format!("{BASE_ACACIA_TOML}{HOST_PROFILES_TOML}")
    } else {
        BASE_ACACIA_TOML.to_owned()
    };
    fs::write(project_dir.join("test-project.acaprj"), manifest).expect("write <name>.acaprj");
    fs::write(project_dir.join("Cargo.toml"), BASE_CARGO_TOML).expect("write Cargo.toml");
    fs::write(
        project_dir.join("assets/worlds/main.acacia"),
        "[node]\nname = \"Main\"\n",
    )
    .expect("write main.acacia");
    fs::write(
        project_dir.join("web/c11-public-sentinel.txt"),
        "c11-public-sentinel-v1\n",
    )
    .expect("write web sentinel");
}

fn apply_host_tweak(project_dir: &Path, tweak: HostTweak) {
    let manifest_path = project_dir.join("test-project.acaprj");
    let cargo_path = project_dir.join("Cargo.toml");
    match tweak {
        HostTweak::None => {}
        HostTweak::AppendReservedStd => {
            let mut text = fs::read_to_string(&manifest_path).expect("read <name>.acaprj");
            text.push_str("\n[build.host.std]\nkind = \"no-std\"\n");
            fs::write(&manifest_path, text).expect("write <name>.acaprj");
        }
        HostTweak::NonBareTripleOnA => {
            let text = fs::read_to_string(&manifest_path).expect("read <name>.acaprj");
            let updated = text.replace(
                "[build.host.a]\nkind = \"no-std\"",
                "[build.host.a]\nkind = \"no-std\"\ntarget = \"aarch64-unknown-linux-gnu\"",
            );
            assert_ne!(updated, text, "failed to rewrite [build.host.a]");
            fs::write(&manifest_path, updated).expect("write <name>.acaprj");
        }
        HostTweak::UnwindRelease => {
            let text = fs::read_to_string(&cargo_path).expect("read Cargo.toml");
            let updated = text.replace(
                "[profile.release]\npanic = \"abort\"",
                "[profile.release]\npanic = \"unwind\"",
            );
            assert_ne!(updated, text, "failed to rewrite [profile.release]");
            fs::write(&cargo_path, updated).expect("write Cargo.toml");
        }
        HostTweak::StdWithHeapBytesOnA => {
            let text = fs::read_to_string(&manifest_path).expect("read <name>.acaprj");
            let updated = text.replace(
                "[build.host.a]\nkind = \"no-std\"",
                "[build.host.a]\nkind = \"std\"\nheap_bytes = 4096",
            );
            assert_ne!(updated, text, "failed to rewrite [build.host.a]");
            fs::write(&manifest_path, updated).expect("write <name>.acaprj");
        }
    }
}

fn snapshot_tree(root: &Path) -> BTreeMap<String, (u64, String)> {
    let mut entries = BTreeMap::new();
    collect_tree(root, root, &mut entries);
    entries
}

fn collect_tree(root: &Path, dir: &Path, out: &mut BTreeMap<String, (u64, String)>) {
    for entry in fs::read_dir(dir).unwrap_or_else(|error| panic!("read {}: {error}", dir.display())) {
        let entry = entry.expect("read dir entry");
        let path = entry.path();
        if entry.file_type().expect("read entry type").is_dir() {
            collect_tree(root, &path, out);
        } else {
            let rel = path
                .strip_prefix(root)
                .expect("relative to snapshot root")
                .to_string_lossy()
                .replace('\\', "/");
            let bytes = fs::read(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
            out.insert(rel, (bytes.len() as u64, sha256_hex(&bytes)));
        }
    }
}

fn run_acacia_build(project_dir: &Path, extra_args: &[&str]) -> Output {
    let mut command = Command::new(acacia_bin());
    command
        .arg("build")
        .arg("--project")
        .arg(project_dir)
        .args(extra_args)
        .env_remove("CARGO_BUILD_TARGET");
    let deadline = Instant::now() + CLI_TIMEOUT;
    acacia_process_supervisor::run_captured(&mut command, "acacia build", Some(deadline), &|| false)
        .unwrap_or_else(|error| panic!("run acacia build {extra_args:?}: {error}"))
}

fn assert_rejected_before_output(
    project_dir: &Path,
    output: &Output,
    expected_stderr: &str,
    before: &BTreeMap<String, (u64, String)>,
) {
    assert_eq!(
        output.status.code(),
        Some(1),
        "unexpected exit status: {:?}",
        output.status
    );
    let stdout = String::from_utf8(output.stdout.clone()).expect("stdout should be valid UTF-8");
    let stderr = String::from_utf8(output.stderr.clone()).expect("stderr should be valid UTF-8");
    assert_eq!(stdout, "", "expected empty stdout on failure, got: {stdout:?}");
    assert_eq!(stderr, expected_stderr, "unexpected stderr");

    assert!(
        !project_dir.join("builds").exists(),
        "failed request must not create builds directory at {}",
        project_dir.join("builds").display()
    );
    let job = recorded_job(project_dir).expect("a failed build leaves its job record");
    assert_eq!(job.status, JobStatus::Failed);
    assert_eq!(
        format!(
            "error: {}\n",
            job.result.expect("a result")["error"]["message"].as_str().unwrap()
        ),
        expected_stderr
    );
    let mut after = snapshot_tree(project_dir);
    after.retain(|path, _| !path.starts_with(JOB_RECORDS));
    assert_eq!(&after, before, "failed build modified project files");
}

#[test]
fn invalid_build_requests_fail_before_publishing_any_output() {
    let cases = [
        (
            "switch-2",
            "release",
            true,
            concat!(
                "unknown target platform 'switch-2'. Valid targets: ",
                "windows, linux, macos, steamos, fedora, ubuntu, android, ios, ios-sim, web, bare",
            ),
        ),
        (
            "web",
            "shipping",
            false,
            "unknown profile 'shipping'. Valid profiles: dev, release",
        ),
    ];

    for (target, profile, is_unknown_platform, expected_message) in cases {
        if is_unknown_platform {
            let err = target
                .parse::<TargetPlatform>()
                .expect_err("unknown target should fail typed parsing");
            assert!(matches!(err, PlatformError::UnknownPlatform(ref actual) if actual == target));
            assert_eq!(err.to_string(), expected_message);
        } else {
            let err = profile
                .parse::<BuildProfile>()
                .expect_err("unknown profile should fail typed parsing");
            assert!(matches!(err, PlatformError::UnknownProfile(ref actual) if actual == profile));
            assert_eq!(err.to_string(), expected_message);
        }

        let temp = tempfile::tempdir().expect("temp project directory");
        let project_dir = temp.path();
        write_base_project(project_dir, false);
        let before = snapshot_tree(project_dir);

        let output = run_acacia_build(project_dir, &["--target", target, "--profile", profile]);
        let expected_stderr = format!("error: {expected_message}\n");
        assert_rejected_before_output(project_dir, &output, &expected_stderr, &before);
    }
}

#[test]
fn host_profile_selection_rejects_invalid_requests_before_any_output() {
    let cases: &[(&[&str], HostTweak, &str)] = &[
        (
            &["--target", "macos", "--host", "x", "--profile", "release"],
            HostTweak::None,
            "error: unknown host profile 'x'; declared profiles: a, b (or the builtin 'std')\n",
        ),
        (
            &["--target", "macos", "--host", "std", "--profile", "release"],
            HostTweak::AppendReservedStd,
            concat!(
                "error: failed to parse project manifest: ",
                "host profile name 'std' is reserved\nin `build.host`\n\n",
            ),
        ),
        (
            &["--target", "bare", "--profile", "release"],
            HostTweak::None,
            concat!(
                "error: target 'bare' requires a [build.host.<name>] profile with ",
                "target = \"<bare triple>\" (for example \"aarch64-unknown-none\"), ",
                "selected with --host or [build.host] default\n",
            ),
        ),
        (
            &["--target", "bare", "--host", "a", "--profile", "release"],
            HostTweak::NonBareTripleOnA,
            concat!(
                "error: [build.host.a].target \"aarch64-unknown-linux-gnu\" ",
                "is not a bare-metal triple ",
                "(expected an OS component of \"none\", like \"aarch64-unknown-none\")\n",
            ),
        ),
        (
            &["--target", "macos", "--host", "a", "--profile", "release"],
            HostTweak::UnwindRelease,
            concat!(
                "error: host profile 'a' requires panic = \"abort\" ",
                "in [profile.release] of the project's Cargo.toml\n",
            ),
        ),
        (
            &[
                "--target",
                "macos",
                "--host",
                "a",
                "--profile",
                "release",
                "--role",
                "server",
            ],
            HostTweak::None,
            "error: no_std hosts cannot be servers; use --host std for a dedicated server build\n",
        ),
        (
            &["--target", "windows", "--host", "a", "--profile", "release"],
            HostTweak::None,
            concat!(
                "error: host profile 'a' is no-std and supports the macos, linux and bare targets; ",
                "'windows' needs a std host\n",
            ),
        ),
        (
            &["--target", "macos", "--host", "a", "--profile", "release"],
            HostTweak::StdWithHeapBytesOnA,
            concat!(
                "error: failed to parse project manifest: ",
                "host profile 'a' is std and does not take heap_bytes; ",
                "the field sizes the bare no_std arena\nin `build.host`\n\n",
            ),
        ),
    ];

    for (args, tweak, expected_stderr) in cases {
        let temp = tempfile::tempdir().expect("temp project directory");
        let project_dir = temp.path();
        write_base_project(project_dir, true);
        apply_host_tweak(project_dir, *tweak);
        let before = snapshot_tree(project_dir);

        let output = run_acacia_build(project_dir, args);
        assert_rejected_before_output(project_dir, &output, expected_stderr, &before);
    }
}
