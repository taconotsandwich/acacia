use acacia_validation::{OracleClass, OracleIndependence, RequirementCriticality};

use super::{count, entry, pixels, text, ClockSpec, ObservationSpec, ScenarioSpec};
use crate::{AcceptanceEnvironment, PlatformTarget, ScenarioAdapter, ScenarioCapability};

const PLATFORM_RUNTIME_ADAPTERS: &[ScenarioAdapter] = &[ScenarioAdapter::PlatformBuild];
const PLATFORM_RUNTIME_CAPABILITIES: &[ScenarioCapability] = &[
    ScenarioCapability::TargetDevice,
    ScenarioCapability::CompleteDescendantContainment,
];
const PLATFORM_RUNTIME_OBSERVATIONS: &[ObservationSpec] = &[
    count("target-probe.frame-count", 3),
    text(
        "target-probe.world-projection",
        "the exact reviewed frame and world projection",
    ),
    text(
        "target-probe.package-provenance",
        "launched package and executable lengths and digests equal their retained producer artifacts",
    ),
    text(
        "target-probe.device-provenance",
        "execution target and device identity equal the retained target-device capability lease",
    ),
];

pub(super) fn entries() -> Vec<super::ScenarioCatalogEntry> {
    vec![
        entry(ScenarioSpec {
            scenario: "build-invalid-request-001",
            requirement: "build.request.invalid-rollback",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::StateTransition,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::None,
            environment: AcceptanceEnvironment::Headless,
            platform_target: None,
            adapters: &[ScenarioAdapter::CliProcess],
            capabilities: &[ScenarioCapability::CompleteDescendantContainment],
            observations: &[
                text(
                    "build.error",
                    "the exact typed rejection selected by the reviewed example row",
                ),
                text(
                    "project.inventory",
                    "byte-for-byte identical to the captured pre-build inventory",
                ),
                text(
                    "output.inventory",
                    "byte-for-byte identical to the captured empty output inventory",
                ),
                count("published-artifact.count", 0),
                count("published-manifest.count", 0),
                count("published-lockfile.count", 0),
                count("partial-staging-tree.count", 0),
            ],
            controls: &[],
        }),
        entry(ScenarioSpec {
            scenario: "build-host-invalid-request-001",
            requirement: "build.host.invalid-rollback",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::StateTransition,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::None,
            environment: AcceptanceEnvironment::Headless,
            platform_target: None,
            adapters: &[ScenarioAdapter::CliProcess],
            capabilities: &[ScenarioCapability::CompleteDescendantContainment],
            observations: &[
                text(
                    "build.error",
                    "the exact typed host rejection selected by the reviewed example row",
                ),
                text(
                    "project.inventory",
                    "byte-for-byte identical to the captured pre-build inventory",
                ),
                text(
                    "output.inventory",
                    "byte-for-byte identical to the captured empty output inventory",
                ),
                count("published-artifact.count", 0),
                count("published-manifest.count", 0),
                count("published-lockfile.count", 0),
                count("partial-staging-tree.count", 0),
            ],
            controls: &[],
        }),
        entry(ScenarioSpec {
            scenario: "build-android-staging-001",
            requirement: "build.android.staging",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::StructuralInspection,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::None,
            environment: AcceptanceEnvironment::Platform,
            platform_target: Some(PlatformTarget::AndroidArm64),
            adapters: &[ScenarioAdapter::PlatformBuild],
            capabilities: &[
                ScenarioCapability::AndroidToolchain,
                ScenarioCapability::CompleteDescendantContainment,
            ],
            observations: &[
                text(
                    "gradle-project.projection",
                    "the required settings, manifest entries, sources, and assets",
                ),
                text(
                    "runtime-library.machine",
                    "AArch64 in arm64-v8a/libacacia_runtime.so",
                ),
                text(
                    "runtime-library.provenance",
                    "the independently inspected retained producer artifact",
                ),
                text(
                    "staging.provenance",
                    "every producer-derived staged runtime, data, and script file length and digest equals its retained producer artifact",
                ),
            ],
            controls: &[],
        }),
        entry(ScenarioSpec {
            scenario: "build-web-export-001",
            requirement: "build.web.export",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::StructuralInspection,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::None,
            environment: AcceptanceEnvironment::Platform,
            platform_target: Some(PlatformTarget::WebWasm32),
            adapters: &[ScenarioAdapter::PlatformBuild],
            capabilities: &[
                ScenarioCapability::WebToolchain,
                ScenarioCapability::CompleteDescendantContainment,
            ],
            observations: &[
                text(
                    "wasm.export",
                    "the real artifact exports acacia_runtime_run_web as a function",
                ),
                text(
                    "javascript.runtime-call",
                    "a directly exported function body calls the exact WebAssembly member",
                ),
                text(
                    "bundle.projection",
                    "index.html, main.js, asset-manifest.json, data files, references, and digests equal the reviewed producer projection",
                ),
                count("managed-boot-script.count", 0),
            ],
            controls: &[],
        }),
        entry(platform_runtime(
            "platform-windows-runtime-launch-001",
            "runtime.platform.windows-launch",
            PlatformTarget::Windows,
        )),
        entry(platform_runtime(
            "platform-ios-runtime-launch-001",
            "runtime.platform.ios-launch",
            PlatformTarget::Ios,
        )),
        entry(platform_runtime(
            "platform-android-runtime-launch-001",
            "runtime.platform.android-launch",
            PlatformTarget::Android,
        )),
        entry(ScenarioSpec {
            scenario: "gpu-quadrant-readback-001",
            requirement: "render.gpu.quadrant-readback",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::ReferenceModel,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::None,
            environment: AcceptanceEnvironment::Gpu,
            platform_target: None,
            adapters: &[ScenarioAdapter::GpuReadback],
            capabilities: &[
                ScenarioCapability::Gpu,
                ScenarioCapability::CompleteDescendantContainment,
            ],
            observations: &[
                pixels("readback.width", 8),
                pixels("readback.height", 6),
                text(
                    "readback.row-layout",
                    "tight rows and 256-byte-aligned padded rows",
                ),
                text(
                    "readback.active-pixels",
                    "every RGBA8 pixel equals the independent CPU quadrant reference",
                ),
                count("tight.trailing-byte-count", 0),
                text(
                    "padded.padding-bytes",
                    "every padding byte in each padded row retains the sentinel value",
                ),
            ],
            controls: &[],
        }),
        entry(ScenarioSpec {
            scenario: "gpu-resize-integrity-001",
            requirement: "render.gpu.resize-integrity",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::ReferenceModel,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::None,
            environment: AcceptanceEnvironment::Gpu,
            platform_target: None,
            adapters: &[ScenarioAdapter::GpuReadback],
            capabilities: &[
                ScenarioCapability::Gpu,
                ScenarioCapability::CompleteDescendantContainment,
            ],
            observations: &[
                text("released-handle.state", "invalid"),
                text(
                    "replacement-handle.identity",
                    "distinct from the released handle",
                ),
                pixels("replacement.width", 7),
                pixels("replacement.height", 2),
                text(
                    "replacement.active-pixels",
                    "exactly 7 by 2 blue RGBA8 pixels",
                ),
                count("replacement.old-row-count", 0),
                count("replacement.red-pixel-count", 0),
                count("replacement.tight-tail-byte-count", 0),
                count("replacement.padding-byte-change-count", 0),
            ],
            controls: &[],
        }),
        entry(ScenarioSpec {
            scenario: "package-diamond-resolution-001",
            requirement: "packages.resolution.diamond",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::ReferenceModel,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::None,
            environment: AcceptanceEnvironment::Headless,
            platform_target: None,
            adapters: &[ScenarioAdapter::CliProcess],
            capabilities: &[ScenarioCapability::CompleteDescendantContainment],
            observations: &[
                count("shared-release.count", 1),
                text(
                    "graph.projection",
                    "the exact reviewed highest-compatible c11-shared graph",
                ),
                text(
                    "lockfile.projection",
                    "the canonical lockfile with exact reviewed source identities, versions, tags, commits, and dependency edges",
                ),
                text(
                    "owned-cache.projection",
                    "the reviewed files and commit identity",
                ),
                text(
                    "readonly-checkout.projection",
                    "the reviewed files and commit identity",
                ),
            ],
            controls: &[],
        }),
        entry(ScenarioSpec {
            scenario: "package-cycle-rejection-001",
            requirement: "packages.resolution.cycle",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::StateTransition,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::None,
            environment: AcceptanceEnvironment::Headless,
            platform_target: None,
            adapters: &[ScenarioAdapter::CliProcess],
            capabilities: &[ScenarioCapability::CompleteDescendantContainment],
            observations: &[
                text(
                    "package.error",
                    "typed circular-dependency c11-cycle-a, c11-cycle-b, c11-cycle-a",
                ),
                count("published-lockfile.count", 0),
                count("published-cache.count", 0),
                count("published-checkout.count", 0),
                count("published-build-artifact.count", 0),
                text(
                    "project.inventory",
                    "byte-for-byte identical to the captured pre-resolution inventory",
                ),
                text(
                    "registry.inventory",
                    "byte-for-byte identical to the captured immutable registry inventory",
                ),
            ],
            controls: &[],
        }),
    ]
}

fn platform_runtime(
    scenario: &'static str,
    requirement: &'static str,
    platform_target: PlatformTarget,
) -> ScenarioSpec<'static> {
    ScenarioSpec {
        scenario,
        requirement,
        criticality: RequirementCriticality::Required,
        oracle_class: OracleClass::ExternalConformance,
        independence: OracleIndependence::IndependentlyDerived,
        clock: ClockSpec::Fixed60,
        environment: AcceptanceEnvironment::Platform,
        platform_target: Some(platform_target),
        adapters: PLATFORM_RUNTIME_ADAPTERS,
        capabilities: PLATFORM_RUNTIME_CAPABILITIES,
        observations: PLATFORM_RUNTIME_OBSERVATIONS,
        controls: &[],
    }
}
