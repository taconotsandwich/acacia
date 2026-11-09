#![forbid(unsafe_code)]

use std::sync::{Mutex, Once, OnceLock};

use acacia_gpu::{GpuDevice, GpuError};

pub use acacia_gpu::test_helpers::{
    GPU_TEST_ADAPTER_ENV, GpuFacts, GpuProbeDisposition, GpuProbeEvidence, GpuProbeFailure,
    GpuProbeFailureClass, GpuRequirement, GpuRequirementParseError, GpuTestAdapterParseError,
    REQUIRE_GPU_ENV, classify_probe, gpu_requirement, gpu_test_adapter_policy,
    gpu_test_graphics_config, parse_gpu_requirement, parse_gpu_test_adapter,
    validate_gpu_test_adapter,
};

struct AvailableGpu {
    // The mutex synchronizes clones with exit teardown; Option lets the hook take the master once.
    device: Mutex<Option<GpuDevice>>,
    facts: GpuFacts,
}

pub struct GpuTestHarness {
    probe: OnceLock<Result<AvailableGpu, GpuProbeFailure>>,
    reported: Once,
    registered: Once,
}

static REGISTERED_HARNESSES: Mutex<Vec<&'static GpuTestHarness>> = Mutex::new(Vec::new());

impl GpuTestHarness {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            probe: OnceLock::new(),
            reported: Once::new(),
            registered: Once::new(),
        }
    }

    pub fn get_or_probe(
        &'static self,
        probe: impl FnOnce() -> Result<GpuDevice, GpuError>,
    ) -> Option<GpuDevice> {
        let requirement = gpu_requirement();
        let result = self.probe.get_or_init(|| {
            probe()
                .and_then(validate_gpu_test_adapter)
                .map(|device| AvailableGpu {
                    facts: GpuFacts::from_device(&device),
                    device: Mutex::new(Some(device)),
                })
                .map_err(|error| GpuProbeFailure::from_gpu_error(&error))
        });
        self.reported.call_once(|| report_probe(result));
        match classify_probe(requirement, result) {
            GpuProbeDisposition::Run => {
                acacia_gpu::test_helpers::track_gpu_test_thread();
                let Ok(available) = result else {
                    unreachable!("a failed probe cannot have a run disposition");
                };
                self.registered.call_once(|| {
                    REGISTERED_HARNESSES
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .push(self);
                    acacia_gpu::test_helpers::register_exit_teardown(
                        drop_registered_harness_devices,
                    );
                });
                // A test panic must not prevent later callers or exit teardown from reaching the master.
                available
                    .device
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .clone()
            }
            GpuProbeDisposition::Skip => None,
            GpuProbeDisposition::Fail => {
                let Err(failure) = result else {
                    unreachable!("a successful probe cannot have a fail disposition");
                };
                panic!(
                    "{REQUIRE_GPU_ENV}=1 requires a usable GPU: {}",
                    failure.evidence_line()
                )
            }
        }
    }

    #[must_use]
    pub fn evidence(&self) -> Option<GpuProbeEvidence<'_>> {
        self.probe.get().map(|result| match result {
            Ok(available) => GpuProbeEvidence::Available(&available.facts),
            Err(failure) => GpuProbeEvidence::Unavailable(failure),
        })
    }
}

fn drop_registered_harness_devices() {
    // Exit teardown must continue even when a test panic poisoned the registry mutex.
    let harnesses: Vec<_> = REGISTERED_HARNESSES
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .drain(..)
        .collect();
    for harness in harnesses {
        let Some(Ok(available)) = harness.probe.get() else {
            continue;
        };
        // A poisoned lock must not strand the backend device during process exit.
        let device = available
            .device
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        drop(device);
    }
}

impl Default for GpuTestHarness {
    fn default() -> Self {
        Self::new()
    }
}

#[must_use]
pub fn linked_gpu() -> Option<GpuDevice> {
    acacia_gpu::test_helpers::try_init_gpu()
}

#[must_use]
pub fn linked_gpu_evidence() -> Option<GpuProbeEvidence<'static>> {
    acacia_gpu::test_helpers::gpu_probe_evidence()
}

#[must_use]
pub fn gpu_or_skip(result: Result<GpuDevice, GpuError>) -> Option<GpuDevice> {
    let result = result
        .and_then(validate_gpu_test_adapter)
        .inspect(|device| eprintln!("{}", GpuFacts::from_device(device).evidence_line()))
        .map_err(|error| GpuProbeFailure::from_gpu_error(&error));
    resolve_probe(result)
}

#[must_use]
pub fn gpu_action_or_skip<T, E>(result: Result<T, E>) -> Option<T>
where
    GpuProbeFailure: From<E>,
{
    let result = result.map_err(GpuProbeFailure::from);
    resolve_probe(result)
}

pub fn report_gpu_facts(device: &GpuDevice) {
    eprintln!("{}", GpuFacts::from_device(device).evidence_line());
}

fn resolve_probe<T>(result: Result<T, GpuProbeFailure>) -> Option<T> {
    resolve_probe_with_requirement(gpu_requirement(), result)
}

fn resolve_probe_with_requirement<T>(
    requirement: GpuRequirement,
    result: Result<T, GpuProbeFailure>,
) -> Option<T> {
    match classify_probe(requirement, &result) {
        GpuProbeDisposition::Run => result.ok(),
        GpuProbeDisposition::Skip => {
            let Err(failure) = &result else {
                unreachable!("a successful probe cannot have a skip disposition");
            };
            eprintln!("{}", failure.evidence_line());
            None
        }
        GpuProbeDisposition::Fail => {
            let Err(failure) = &result else {
                unreachable!("a successful probe cannot have a fail disposition");
            };
            panic!(
                "{REQUIRE_GPU_ENV}=1 requires a usable GPU: {}",
                failure.evidence_line()
            )
        }
    }
}

fn report_probe(result: &Result<AvailableGpu, GpuProbeFailure>) {
    match result {
        Ok(available) => eprintln!("{}", available.facts.evidence_line()),
        Err(failure) => eprintln!("{}", failure.evidence_line()),
    }
}

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;
