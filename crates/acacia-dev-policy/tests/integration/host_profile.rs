use std::{
    fs,
    path::Path,
    process::{Command, Output, Stdio},
};

struct Profile {
    root: tempfile::TempDir,
}

impl Profile {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        assert!(
            Command::new("git")
                .args(["init", "-q"])
                .arg(root.path())
                .env_remove("GIT_DIR")
                .env_remove("GIT_WORK_TREE")
                .env_remove("GIT_INDEX_FILE")
                .stdin(Stdio::null())
                .status()
                .unwrap()
                .success()
        );
        fs::write(
            root.path().join("startup.sh"),
            r#"
uname() { printf '%s\n' "$PROFILE_OS"; }
nproc() { printf '%s\n' "$PROFILE_CPUS"; }
awk() { printf '%s\n' "$PROFILE_MEMORY"; }
sysctl() {
    case "$2" in
    hw.ncpu) printf '%s\n' "$PROFILE_CPUS" ;;
    hw.memsize) printf '%s\n' "$PROFILE_MEMORY" ;;
    machdep.cpu.brand_string) printf 'Apple M4\n' ;;
    esac
}
powershell() { printf '%s %s\r\n' "$PROFILE_CPUS" "$PROFILE_MEMORY"; }
xcrun() { printf '{"devices":{}}\n'; }
cat() {
    case "$1" in
    /sys/fs/cgroup/memory.max) printf '%s\n' "$PROFILE_MEMORY_LIMIT" ;;
    /sys/fs/cgroup/cpu.max) printf '%s\n' "$PROFILE_CPU_LIMIT" ;;
    *) command cat "$@" ;;
    esac
}
"#,
        )
        .unwrap();
        Self { root }
    }

    fn command(&self, os: &str, cpus: usize, gib: u64) -> Command {
        let path = |path: &Path| path.to_string_lossy().replace('\\', "/");
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.config/just/host-profile");
        let mut command = super::line_endings::bash_command();
        command.args(["-ec", r#"
. "$1" "$2"
printf '%s %s %s %s %s\n' "$ACACIA_CHECK_RATIO" "$CARGO_BUILD_JOBS" "$RUST_TEST_THREADS" "$NEXTEST_TEST_THREADS" "$ACACIA_CHECK_JOBS"
"#, "host-profile"]).arg(path(&script)).arg(path(self.root.path()))
            .env("BASH_ENV", path(&self.root.path().join("startup.sh")))
            .env("PROFILE_OS", os).env("PROFILE_CPUS", cpus.to_string())
            .env("PROFILE_MEMORY", (gib * 1_073_741_824).to_string())
            .env("PROFILE_MEMORY_LIMIT", "max").env("PROFILE_CPU_LIMIT", "max 100000")
            .env_remove("RUST_TEST_THREADS").env_remove("NEXTEST_TEST_THREADS")
            .env_remove("ACACIA_CHECK_JOBS")
            .env_remove("CARGO_BUILD_JOBS").env_remove("ACACIA_CHECK_RATIO")
            .env_remove("ACACIA_CHECK_SETTINGS").env_remove("ACACIA_CHECK_UNIT").stdin(Stdio::null());
        command
    }
}

fn assert_profile(output: Output, ratio: &str, jobs: usize) {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!("{ratio} {jobs} {jobs} {jobs} {}\n", (jobs / 2).max(1))
    );
}

#[test]
fn bare_metal_defaults_keep_the_mac_profiles() {
    let profile = Profile::new();
    for (os, cpus, memory, jobs) in [
        ("Darwin", 4, 8, 4),
        ("Darwin", 8, 16, 8),
        ("MINGW64_NT", 20, 16, 8),
        ("Linux", 8, 4, 2),
    ] {
        assert_profile(
            profile.command(os, cpus, memory).output().unwrap(),
            "1:2",
            jobs,
        );
    }
    assert_profile(
        profile
            .command("Darwin", 12, 32)
            .env("CARGO_BUILD_JOBS", "4")
            .output()
            .unwrap(),
        "1:2",
        4,
    );
}

#[test]
fn each_ratio_controls_every_run_setting() {
    let profile = Profile::new();
    for (ratio, jobs) in [("1:2", 2), ("1:1", 4), ("2:1", 8)] {
        assert_profile(
            profile
                .command("Linux", 8, 4)
                .env("ACACIA_CHECK_RATIO", ratio)
                .output()
                .unwrap(),
            ratio,
            jobs,
        );
    }
    assert_profile(
        profile
            .command("MINGW64_NT", 20, 16)
            .env("ACACIA_CHECK_RATIO", "1:1")
            .output()
            .unwrap(),
        "1:1",
        8,
    );
}

#[test]
fn cgroup_limits_bound_bare_metal_run_capacity() {
    let profile = Profile::new();
    for (ratio, jobs) in [("1:2", 2), ("1:1", 4), ("2:1", 8)] {
        assert_profile(
            profile
                .command("Linux", 64, 128)
                .env("PROFILE_MEMORY_LIMIT", "4294967296")
                .env("PROFILE_CPU_LIMIT", "800000 100000")
                .env("ACACIA_CHECK_RATIO", ratio)
                .output()
                .unwrap(),
            ratio,
            jobs,
        );
    }
}

#[test]
fn fixed_workers_use_one_to_one_without_loading_bare_metal_settings() {
    let profile = Profile::new();
    fs::create_dir(profile.root.path().join("local")).unwrap();
    fs::write(
        profile.root.path().join("local/check.env"),
        "export ACACIA_CHECK_RATIO=1:2\nexport CARGO_BUILD_JOBS=1\n",
    )
    .unwrap();
    for ratio in ["1:2", "1:1", "2:1"] {
        let mut command = profile.command("Linux", 64, 128);
        command
            .env("ACACIA_CHECK_UNIT", "1")
            .env("ACACIA_CHECK_RATIO", ratio)
            .env("PROFILE_MEMORY_LIMIT", "8589934592")
            .env("PROFILE_CPU_LIMIT", "800000 100000");
        assert_profile(command.output().unwrap(), "1:1", 8);
        assert_profile(
            command
                .env("ACACIA_CHECK_SETTINGS", profile.root.path().join("missing"))
                .env("CARGO_BUILD_JOBS", "8")
                .output()
                .unwrap(),
            "1:1",
            8,
        );
    }
}

#[test]
fn local_settings_load_automatically_and_explicit_environment_wins() {
    let profile = Profile::new();
    fs::create_dir(profile.root.path().join("local")).unwrap();
    fs::write(
        profile.root.path().join("local/check.env"),
        "export ACACIA_CHECK_RATIO=2:1\n",
    )
    .unwrap();
    assert_profile(profile.command("Linux", 8, 4).output().unwrap(), "2:1", 8);
    assert_profile(
        profile
            .command("Linux", 8, 4)
            .env("ACACIA_CHECK_RATIO", "1:2")
            .output()
            .unwrap(),
        "1:2",
        2,
    );
}

#[test]
fn explicit_settings_file_is_required_and_can_live_outside_the_checkout() {
    let profile = Profile::new();
    let settings = tempfile::NamedTempFile::new().unwrap();
    fs::write(settings.path(), "export ACACIA_CHECK_RATIO=1:1\n").unwrap();
    assert_profile(
        profile
            .command("Linux", 8, 4)
            .env("ACACIA_CHECK_SETTINGS", settings.path())
            .output()
            .unwrap(),
        "1:1",
        4,
    );
    let output = profile
        .command("Linux", 8, 4)
        .env("ACACIA_CHECK_SETTINGS", profile.root.path().join("missing"))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("settings file does not exist"));
}

#[test]
fn invalid_ratios_and_job_caps_fail_before_starting_a_run() {
    let profile = Profile::new();
    for ratio in ["", "1:3", "3:1", "1/2"] {
        let output = profile
            .command("Darwin", 8, 16)
            .env("ACACIA_CHECK_RATIO", ratio)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&output.stderr).contains("ACACIA_CHECK_RATIO"));
    }
    for jobs in ["0", "00", "-1", "many"] {
        let output = profile
            .command("Darwin", 8, 16)
            .env("CARGO_BUILD_JOBS", jobs)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(String::from_utf8_lossy(&output.stderr).contains("CARGO_BUILD_JOBS"));
    }
}

#[test]
fn explicit_profiles_accept_empty_and_multi_digit_job_counts() {
    let profile = Profile::new();
    for os in ["Darwin", "Linux", "MINGW64_NT"] {
        for (value, jobs) in [
            ("", 4),
            ("4", 4),
            ("12", 12),
            ("24", 24),
            ("01", 1),
            ("08", 8),
        ] {
            assert_profile(
                profile
                    .command(os, 4, 8)
                    .env("CARGO_BUILD_JOBS", value)
                    .output()
                    .unwrap(),
                "1:2",
                jobs,
            );
        }
    }
}

#[test]
fn preset_test_threads_and_step_width_win_on_every_host() {
    let profile = Profile::new();
    fs::create_dir(profile.root.path().join("local")).unwrap();
    fs::write(profile.root.path().join("local/check.env"),
        "export RUST_TEST_THREADS=77\nexport NEXTEST_TEST_THREADS=77\nexport ACACIA_CHECK_JOBS=77\n").unwrap();
    for os in ["Darwin", "Linux", "MINGW64_NT"] {
        let output = profile
            .command(os, 8, 16)
            .env("CARGO_BUILD_JOBS", "4")
            .env("RUST_TEST_THREADS", "3")
            .env("NEXTEST_TEST_THREADS", "5")
            .env("ACACIA_CHECK_JOBS", "1")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(String::from_utf8(output.stdout).unwrap(), "1:2 4 3 5 1\n");
        assert_profile(
            profile
                .command(os, 8, 16)
                .env("RUST_TEST_THREADS", "")
                .env("NEXTEST_TEST_THREADS", "")
                .env("ACACIA_CHECK_JOBS", "")
                .output()
                .unwrap(),
            "1:2",
            8,
        );
    }
}

#[cfg(windows)]
#[test]
fn native_jobserver_preserves_arguments_and_shares_its_pool() {
    let temporary = tempfile::tempdir().unwrap();
    let token_probe = temporary.path().join("token.ps1");
    fs::write(
        &token_probe,
        r#"
$ErrorActionPreference = "Stop"
$name = ($env:CARGO_MAKEFLAGS -split "--jobserver-auth=")[1]
$sem = [Threading.Semaphore]::OpenExisting($name)
try {
    [void]$sem.Release()
    if (-not $sem.WaitOne(0)) { throw "cannot reacquire implicit token" }
}
finally { $sem.Dispose() }
"#,
    )
    .unwrap();
    let probe = temporary.path().join("argv.sh");
    fs::write(
        &probe,
        r#"
set -eu
powershell -NoProfile -ExecutionPolicy Bypass -File "$1"
shift
[ "$CARGO_MAKEFLAGS" = "${JOBSERVER_EXPECTED_FLAGS-$CARGO_MAKEFLAGS}" ]
case "$CARGO_MAKEFLAGS" in
*--jobserver-auth=acacia-check-*) ;;
*) exit 9 ;;
esac
printf '%s\0' "$@"
"#,
    )
    .unwrap();
    let helper =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.config/just/jobserver-windows.ps1");
    let outer = temporary.path().join("outer.ps1");
    fs::write(
        &outer,
        r#"
param([int]$Jobs, [string]$Bash, [string]$EncodedArguments)
$ErrorActionPreference = "Stop"
$semaphore = $null
$env:CARGO_MAKEFLAGS = $null
$env:MAKEFLAGS = $null
try {
    if ($env:JOBSERVER_INHERITED_FLAG) {
        $name = "acacia-check-parent-" + [Guid]::NewGuid().ToString("N")
        $semaphore = [Threading.Semaphore]::new(7, [int]::MaxValue, $name)
        $flags = "-j --jobserver-auth=$name"
        [Environment]::SetEnvironmentVariable($env:JOBSERVER_INHERITED_FLAG, $flags)
        $env:JOBSERVER_EXPECTED_FLAGS = $flags
    }
    & $env:JOBSERVER_HELPER $Jobs $Bash $EncodedArguments
    exit $LASTEXITCODE
}
finally { if ($semaphore) { $semaphore.Dispose() } }
"#,
    )
    .unwrap();
    let mut command = super::line_endings::bash_command();
    command.args(["-ec", r#"
encoded=$(jq -cnr --args '$ARGS.positional | tojson | @base64' -- "$2" "$3" "with spaces" "$JOBSERVER_QUOTED_ARGUMENT" "" "$JOBSERVER_LITERAL_ARGUMENT")
exec powershell -NoProfile -ExecutionPolicy Bypass -File "$(cygpath -w "$1")" 8 "$(cygpath -w "$BASH")" "$encoded"
"#, "jobserver-test"])
        .arg(outer.to_string_lossy().replace('\\', "/"))
        .env("JOBSERVER_HELPER", &helper)
        .arg(probe.to_string_lossy().replace('\\', "/"))
        .arg(token_probe.to_string_lossy().replace('\\', "/"))
        .env("JOBSERVER_QUOTED_ARGUMENT", "literal\"quotes\"")
        .env("JOBSERVER_LITERAL_ARGUMENT", "literal$argument")
        .env_remove("BASH_ENV").stdin(Stdio::null());
    for inherited in ["", "CARGO_MAKEFLAGS", "MAKEFLAGS"] {
        let output = command
            .env("JOBSERVER_INHERITED_FLAG", inherited)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            output.stdout,
            b"with spaces\0literal\"quotes\"\0\0literal$argument\0"
        );
    }
}
