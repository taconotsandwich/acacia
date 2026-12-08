//! The memory cap on a mutation run's test processes. A mutant can make code
//! allocate without end, and a test binary that outgrows the machine brings
//! the kernel's OOM killer down on whatever it picks first. On Linux,
//! cargo-mutants starts each test process through this binary's runner
//! (`super::runner`) in a transient systemd user scope the kernel holds to
//! `MemoryMax`, with no swap, so a runaway fails its own tests and nothing
//! else, and nothing the test starts outlives it.

use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
};

use super::RUNNER;

/// The `systemd-run` arguments that start a command in a capped scope. The
/// scope is delegated, so the runner may make the cgroup it runs the test in.
const SCOPE: [&str; 10] = [
    "--user",
    "--scope",
    "--quiet",
    "--collect",
    "-p",
    "Delegate=yes",
    "-p",
    "MemoryMax=8G",
    "-p",
    "MemorySwapMax=0",
];

/// `MemoryMax=8G` of `SCOPE` in bytes, as the scope's `memory.max` reads.
#[cfg(target_os = "linux")]
pub(super) const MEMORY_MAX: u64 = 8 << 30;

/// The memory limit of the cgroup this process runs in, where
/// `.config/just/host-profile` reads it.
const CGROUP_LIMIT: &str = "/sys/fs/cgroup/memory.max";

/// How a run bounds the memory of its test processes.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum TestMemory {
    /// Each test process runs in a capped scope of its own.
    Scope,
    /// No scope can be made, and the cgroup the whole run is in holds it to
    /// this many bytes.
    Cgroup(u64),
    /// macOS and Windows: no cap.
    Uncapped,
}

/// The cargo-mutants arguments that bound a run's test processes. Probes
/// once, before any test runs, that the runner can run a command in a scope,
/// and prints how the run is bounded.
pub(super) fn arguments(root: &Path) -> Result<Vec<String>, String> {
    let gate = gate()?;
    let memory = decide(
        std::env::consts::OS,
        || scope_works(&gate),
        || fs::read_to_string(CGROUP_LIMIT).ok(),
    )?;
    if let Some(line) = memory.announcement() {
        println!("{line}");
    }
    match memory {
        TestMemory::Scope => Ok(runner(&host(root)?, &gate)),
        TestMemory::Cgroup(_) | TestMemory::Uncapped => Ok(Vec::new()),
    }
}

/// Checks, once cargo-mutants has run, that the test processes `arguments`
/// put in scopes could still start them.
pub(super) fn confirm(arguments: &[String]) -> Result<(), String> {
    confirmed(!arguments.is_empty(), || gate().and_then(|gate| scope_works(&gate)))
}

/// Whether the outcomes of a run whose test processes ran in scopes, when
/// `in_scopes`, can be trusted, as `scope_works` probes again after it. A
/// test process whose scope cannot start fails without running, and
/// cargo-mutants counts its mutant as caught; a user's systemd manager can
/// go away during a run, as when the kernel's OOM killer takes it, and every
/// test after that fails so. A run bounded otherwise has nothing to recheck.
pub(super) fn confirmed(in_scopes: bool, scope_works: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    if !in_scopes {
        return Ok(());
    }
    scope_works().map_err(|failure| {
        format!(
            "the systemd user scope stopped working during the run: `systemd-run {}` now fails ({failure}); a \
             test process that cannot start its scope fails without running and its mutant counts as caught, so \
             this run's outcomes cannot be trusted; rerun it",
            SCOPE.join(" ")
        )
    })
}

/// How a run on `os` bounds its test processes: in a scope when
/// `scope_works`, else by its cgroup's `memory.max` as `cgroup_limit` reads
/// it, when that is finite. A Linux run never goes unbounded.
pub(super) fn decide(
    os: &str,
    scope_works: impl FnOnce() -> Result<(), String>,
    cgroup_limit: impl FnOnce() -> Option<String>,
) -> Result<TestMemory, String> {
    if os != "linux" {
        return Ok(TestMemory::Uncapped);
    }
    let Err(failure) = scope_works() else {
        return Ok(TestMemory::Scope);
    };
    let limit = cgroup_limit();
    match limit.as_deref().map(str::trim).map(str::parse::<u64>) {
        Some(Ok(bytes)) => Ok(TestMemory::Cgroup(bytes)),
        _ => Err(format!(
            "cannot bound the memory of mutation test processes: `systemd-run {}` failed ({failure}), and \
             {CGROUP_LIMIT} sets no limit ({}); a runaway mutant could take the machine's memory",
            SCOPE.join(" "),
            limit.as_deref().map_or("unreadable", str::trim)
        )),
    }
}

impl TestMemory {
    /// The line a run prints about its bound, if it has one.
    pub(super) fn announcement(&self) -> Option<String> {
        match self {
            Self::Scope => Some(format!(
                "==> Each test process runs in a systemd user scope, which ends with it: {}",
                SCOPE.join(" ")
            )),
            Self::Cgroup(bytes) => Some(format!(
                "==> No systemd user scope for test processes; this run is bounded by its cgroup's memory \
                 limit, {} MiB",
                bytes / 1_048_576
            )),
            Self::Uncapped => None,
        }
    }
}

/// The `--cargo-test-arg`s that make cargo start each test binary of `host`
/// through `gate`'s runner in a capped scope. cargo-mutants gives them only
/// to the `cargo test` that runs the tests, so no build or cache key
/// changes: cargo configuration rather than a `CARGO_*` variable, which
/// sccache would hash.
pub(super) fn runner(host: &str, gate: &str) -> Vec<String> {
    let program: Vec<_> = std::iter::once("systemd-run")
        .chain(SCOPE)
        .chain(["--", gate, RUNNER])
        .map(|arg| toml_edit::Value::from(arg).to_string())
        .collect();
    vec![
        "--cargo-test-arg=--config".to_string(),
        format!("--cargo-test-arg=target.{host}.runner=[{}]", program.join(",")),
    ]
}

/// Whether the runner can run `true` in a capped scope, as it runs each test
/// binary.
fn scope_works(gate: &str) -> Result<(), String> {
    let output = Command::new("systemd-run")
        .args(SCOPE)
        .args(["--", gate, RUNNER, "true"])
        .stdin(Stdio::null())
        .output()
        .map_err(|error| error.to_string())?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_string())
    }
}

/// This binary, which holds the runner.
fn gate() -> Result<String, String> {
    let path = std::env::current_exe().map_err(|error| format!("locate acacia-dev-check: {error}"))?;
    path.into_os_string()
        .into_string()
        .map_err(|path| format!("acacia-dev-check's path is not UTF-8: {path:?}"))
}

/// The host triple of the toolchain `root` builds with.
fn host(root: &Path) -> Result<String, String> {
    let output = Command::new("rustc")
        .current_dir(root)
        .arg("-vV")
        .output()
        .map_err(|error| format!("run rustc -vV: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "rustc -vV failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    host_line(&String::from_utf8_lossy(&output.stdout))
        .map(str::to_owned)
        .ok_or_else(|| "rustc -vV names no host".to_string())
}

/// The host triple in `rustc -vV` output.
pub(super) fn host_line(version: &str) -> Option<&str> {
    version.lines().find_map(|line| line.strip_prefix("host: "))
}

#[cfg(test)]
#[path = "../tests/mutants/memory.rs"]
mod tests;
