//! Host GPU capability check for mutation runs, reusing the verifier's
//! `probe::gpu-adapter-any` recipe so `just prove mutants` and `just check gpu`
//! share one decision.

use std::{
    path::Path,
    process::{Command, Output},
};

use acacia_dev_support::process_helpers::exit_status_label;

/// The verifier probe recipe that decides whether this host has a usable GPU.
pub(super) const GPU_PROBE_RECIPE: &str = "probe::gpu-adapter-any";

/// The automake exit code `acacia-dev-probe` returns when a capability is
/// unavailable on this host rather than broken.
const UNAVAILABLE_STATUS: i32 = 77;

const ADAPTER_PREFIX: &str = "gpu adapter: ";

/// Whether this host has a usable GPU for mutation tests, and on which adapter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum GpuStatus {
    /// `probe::gpu-adapter-any` succeeded and reported this adapter description.
    Available(String),
    /// `probe::gpu-adapter-any` exited 77: no usable GPU on this host.
    Unavailable,
}

impl GpuStatus {
    pub(super) fn has_gpu(&self) -> bool {
        matches!(self, Self::Available(_))
    }

    pub(super) fn announce(&self) -> String {
        match self {
            Self::Available(adapter) => format!("==> GPU tests: on ({adapter})"),
            Self::Unavailable => "==> GPU tests: off (no usable GPU)".to_string(),
        }
    }

    /// Combines this host probe result with the `gpu`-tier steps selected for
    /// one package run (and whether the package has any `gpu` ledger entries).
    pub(super) fn for_package(&self, steps: Vec<String>, has_gpu_entries: bool) -> PackageGpu {
        match self {
            Self::Available(adapter) if !steps.is_empty() => PackageGpu::Ran {
                adapter: adapter.clone(),
                steps,
            },
            Self::Available(adapter) => PackageGpu::NoneForPackage {
                adapter: adapter.clone(),
                has_gpu_entries,
            },
            Self::Unavailable => PackageGpu::NoHostGpu,
        }
    }
}

/// Per-package GPU test status for a single mutation run, combining the host
/// probe result with the `gpu`-tier steps selected for that package's tests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum PackageGpu {
    /// Host has a usable GPU and at least one `gpu`-tier step covers this run.
    Ran { adapter: String, steps: Vec<String> },
    /// Host has a usable GPU, but no `gpu`-tier step covers this package's
    /// tests, so any `gpu` ledger entries stay uncounted.
    NoneForPackage { adapter: String, has_gpu_entries: bool },
    /// Host has no usable GPU (`probe::gpu-adapter-any` exited 77).
    NoHostGpu,
}

impl PackageGpu {
    pub(super) fn gpu_tests_ran(&self) -> bool {
        matches!(self, Self::Ran { .. })
    }

    pub(super) fn adapter(&self) -> Option<&str> {
        match self {
            Self::Ran { adapter, .. } | Self::NoneForPackage { adapter, .. } => Some(adapter.as_str()),
            Self::NoHostGpu => None,
        }
    }

    pub(super) fn steps(&self) -> &[String] {
        match self {
            Self::Ran { steps, .. } => steps.as_slice(),
            Self::NoneForPackage { .. } | Self::NoHostGpu => &[],
        }
    }

    pub(super) fn status_label(&self) -> &'static str {
        match self {
            Self::Ran { .. } => "ran",
            Self::NoneForPackage {
                has_gpu_entries: true, ..
            } => "no-gpu-step-uncounted",
            Self::NoneForPackage {
                has_gpu_entries: false, ..
            } => "no-gpu-step",
            Self::NoHostGpu => "no-host-gpu",
        }
    }

    pub(super) fn announce_for(&self, package: &str) -> Option<String> {
        match self {
            Self::Ran { adapter, steps } => Some(format!(
                "==> GPU tests: on for {package} ({adapter}; steps: {})",
                steps.join(", ")
            )),
            Self::NoneForPackage {
                has_gpu_entries: true, ..
            } => Some(format!(
                "==> GPU tests: none for {package} (gpu entries stay uncounted)"
            )),
            Self::NoneForPackage {
                has_gpu_entries: false, ..
            } => Some(format!("==> GPU tests: none for {package}")),
            Self::NoHostGpu => None,
        }
    }

    pub(super) fn describe(&self) -> String {
        match self {
            Self::Ran { adapter, .. } => format!("gpu tests on {adapter}"),
            Self::NoneForPackage {
                adapter,
                has_gpu_entries: true,
            } => format!("gpu tests off (no gpu-tier step for package; gpu entries uncounted; host {adapter})"),
            Self::NoneForPackage {
                adapter,
                has_gpu_entries: false,
            } => format!("gpu tests off (no gpu-tier step for package; host {adapter})"),
            Self::NoHostGpu => "gpu tests off (no usable GPU)".to_string(),
        }
    }
}

pub(super) fn probe(root: &Path) -> Result<GpuStatus, String> {
    let output = probe_command(root)
        .output()
        .map_err(|error| format!("run {GPU_PROBE_RECIPE}: {error}"))?;
    parse_probe_output(&output)
}

pub(super) fn probe_command(root: &Path) -> Command {
    let mut command = Command::new("just");
    command.current_dir(root).arg(GPU_PROBE_RECIPE);
    command
}

fn parse_probe_output(output: &Output) -> Result<GpuStatus, String> {
    if output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let adapter = extract_adapter(&stderr)
            .or_else(|| extract_adapter(&stdout))
            .ok_or_else(|| format!("{GPU_PROBE_RECIPE} succeeded without naming a GPU adapter"))?;
        return Ok(GpuStatus::Available(adapter));
    }
    if output.status.code() == Some(UNAVAILABLE_STATUS) {
        return Ok(GpuStatus::Unavailable);
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let detail = last_detail(&stderr).or_else(|| last_detail(&stdout));
    match detail {
        Some(detail) => Err(format!(
            "{GPU_PROBE_RECIPE} failed with {}: {detail}",
            exit_status_label(output.status)
        )),
        None => Err(format!(
            "{GPU_PROBE_RECIPE} failed with {}",
            exit_status_label(output.status)
        )),
    }
}

fn extract_adapter(text: &str) -> Option<String> {
    text.lines().rev().find_map(|line| {
        let trimmed = line.trim_end_matches('\r').trim();
        let adapter = trimmed.strip_prefix(ADAPTER_PREFIX)?.trim();
        (!adapter.is_empty()).then(|| adapter.to_string())
    })
}

fn last_detail(text: &str) -> Option<String> {
    text.lines().rev().find_map(|line| {
        let line = line.trim_end_matches('\r');
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("error: recipe `") || is_cargo_status(line) {
            return None;
        }
        Some(trimmed.to_string())
    })
}

/// Cargo right-aligns its status verb to 12 columns (e.g. `   Compiling ...`).
fn is_cargo_status(line: &str) -> bool {
    let bytes = line.as_bytes();
    if bytes.len() < 13 || bytes[12] != b' ' || bytes[0] != b' ' {
        return false;
    }
    let prefix = &line[..12];
    let verb = prefix.trim_start_matches(' ');
    let mut chars = verb.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_uppercase() && chars.all(|ch| ch.is_ascii_lowercase())
}

#[cfg(test)]
#[path = "../tests/mutants/gpu.rs"]
mod tests;
