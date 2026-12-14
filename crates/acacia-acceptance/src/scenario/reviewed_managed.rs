mod abi;
mod artifact;
mod field;
mod lifecycle;
mod process;
mod protocol;

use std::collections::BTreeSet;

use crate::{AcceptanceWorld, FixtureSourceKind, FixtureWorkspace, executable_artifact::ContentDigest};

#[cfg(test)]
pub(in crate::scenario) use abi::{
    ManagedAbiObservation, ManagedAbiViolation, observe_managed_abi, qualify_managed_abi,
};
#[cfg(test)]
pub(in crate::scenario) use artifact::{
    FieldIdentityArtifact, ManagedExternalFileArtifact, ManagedNegativeControlArtifact, ManagedProducerArtifact,
    ManagedProducerFileArtifact, ManagedTeardownArtifact, ManagedWorkerResult,
};
pub(in crate::scenario) use artifact::{ManagedClockArtifact, ManagedWorkerArtifact, ManagedWorkerCase};
#[cfg(test)]
pub(in crate::scenario) use protocol::{EVIDENCE_FILE, PRODUCER_FILES, publish_worker_result, worker_paths};
pub(in crate::scenario) use protocol::{
    MANAGED_CLOCK_ENV, RESULT_FILE, WORKER_RESULT_ENV, WORKER_ROOT_ENV, read_strict_result, worker_clr_environment,
};

const FIXTURE_NAME: &str = "managed_runtime";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ManagedScenario {
    Abi,
    Lifecycle,
    FieldBoundary,
}

impl ManagedScenario {
    fn from_world(world: &AcceptanceWorld) -> Result<Self, String> {
        match world.scope.plan().execution_id().scenario_id().as_str() {
            "managed-abi-marker-001" => Ok(Self::Abi),
            "managed-lifecycle-001" => Ok(Self::Lifecycle),
            "managed-field-boundary-001" => Ok(Self::FieldBoundary),
            other => Err(format!("reviewed managed binding does not own scenario `{other}`")),
        }
    }

    const fn worker_case(self) -> ManagedWorkerCase {
        match self {
            Self::Abi => ManagedWorkerCase::AbiReadiness,
            Self::Lifecycle => ManagedWorkerCase::Lifecycle,
            Self::FieldBoundary => ManagedWorkerCase::FieldBoundary,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum ReviewedManagedAssertion {
    AbiMarker,
    SessionReadiness,
    EngineAssemblyProvenance,
    LifecycleTrace,
    AttachmentConsumed,
    TeardownOrder,
    FieldProjection,
    FieldRejectionControls,
}

#[derive(Debug, Default)]
pub(crate) struct ReviewedManagedDriver {
    scenario: Option<ManagedScenario>,
    artifact: Option<ManagedWorkerArtifact>,
    recorded: BTreeSet<ReviewedManagedAssertion>,
    controls_recorded: bool,
}

impl AcceptanceWorld {
    pub fn prepare_reviewed_managed_given(&mut self) -> Result<(), String> {
        if self.reviewed_managed.scenario.is_some() {
            return Err("reviewed managed Given executed more than once".to_owned());
        }
        let scenario = ManagedScenario::from_world(self)?;
        let identity = self
            .scope
            .fixture_identity(FixtureSourceKind::Local, FIXTURE_NAME)?
            .clone();
        let workspace = FixtureWorkspace::copy_from_identity(&identity)
            .map_err(|error| format!("copy reviewed managed fixture: {error}"))?;
        self.scope.install_fixture(workspace)?;
        self.reviewed_managed.scenario = Some(scenario);
        Ok(())
    }

    pub fn execute_reviewed_managed_when(&mut self) -> Result<(), String> {
        let scenario = self
            .reviewed_managed
            .scenario
            .ok_or_else(|| "reviewed managed When ran before Given".to_owned())?;
        if self.reviewed_managed.artifact.is_some() {
            return Err("reviewed managed When executed more than once".to_owned());
        }
        let artifact = process::execute(&mut self.scope, scenario.worker_case())?;
        self.reviewed_managed.artifact = Some(artifact);
        Ok(())
    }

    pub fn record_reviewed_managed_then(&mut self, assertion: ReviewedManagedAssertion) -> Result<(), String> {
        let scenario = self
            .reviewed_managed
            .scenario
            .ok_or_else(|| "reviewed managed Then ran before Given".to_owned())?;
        let artifact = self
            .reviewed_managed
            .artifact
            .as_ref()
            .ok_or_else(|| "reviewed managed Then ran before When".to_owned())?
            .clone();
        let required_scenario = match assertion {
            ReviewedManagedAssertion::AbiMarker
            | ReviewedManagedAssertion::SessionReadiness
            | ReviewedManagedAssertion::EngineAssemblyProvenance => ManagedScenario::Abi,
            ReviewedManagedAssertion::LifecycleTrace
            | ReviewedManagedAssertion::AttachmentConsumed
            | ReviewedManagedAssertion::TeardownOrder => ManagedScenario::Lifecycle,
            ReviewedManagedAssertion::FieldProjection | ReviewedManagedAssertion::FieldRejectionControls => {
                ManagedScenario::FieldBoundary
            }
        };
        if scenario != required_scenario {
            return Err(format!(
                "reviewed managed assertion {assertion:?} does not belong to {scenario:?}"
            ));
        }
        if !self.reviewed_managed.recorded.insert(assertion) {
            return Err(format!(
                "reviewed managed assertion {assertion:?} was verified more than once"
            ));
        }
        match (scenario, assertion) {
            (ManagedScenario::Abi, ReviewedManagedAssertion::AbiMarker) => {
                let observation = abi::observe_managed_abi(&artifact)
                    .map_err(|violation| format!("observe managed ABI result: {violation:?}"))?;
                abi::verify_marker(&observation)
            }
            (ManagedScenario::Abi, ReviewedManagedAssertion::SessionReadiness) => {
                let observation = abi::observe_managed_abi(&artifact)
                    .map_err(|violation| format!("observe managed ABI result: {violation:?}"))?;
                abi::verify_readiness(&observation)
            }
            (ManagedScenario::Abi, ReviewedManagedAssertion::EngineAssemblyProvenance) => {
                let observation = abi::observe_managed_abi(&artifact)
                    .map_err(|violation| format!("observe managed ABI result: {violation:?}"))?;
                abi::verify_provenance(&observation)?;
                self.verify_managed_abi_controls(&artifact)
            }
            (ManagedScenario::Lifecycle, assertion) => {
                let observation = lifecycle::observe(&artifact)?;
                lifecycle::verify(&observation, assertion)
            }
            (ManagedScenario::FieldBoundary, ReviewedManagedAssertion::FieldProjection) => {
                let observation = field::observe(&artifact)?;
                field::verify_projection(&observation)
            }
            (ManagedScenario::FieldBoundary, ReviewedManagedAssertion::FieldRejectionControls) => {
                let observation = field::observe(&artifact)?;
                field::verify_rejection_controls(&observation)
            }
            _ => unreachable!("scenario match verified above"),
        }
    }

    fn verify_managed_abi_controls(&mut self, artifact: &ManagedWorkerArtifact) -> Result<(), String> {
        if self.reviewed_managed.controls_recorded {
            return Err("reviewed managed ABI controls were verified more than once".to_owned());
        }
        let baseline = abi::reviewed_control_baseline(artifact)
            .map_err(|violation| format!("construct managed ABI control baseline: {violation:?}"))?;
        abi::qualify_managed_abi(&baseline)
            .map_err(|violation| format!("reviewed managed ABI control baseline did not qualify: {violation:?}"))?;
        for control in abi_controls() {
            let mut mutated = baseline.clone();
            match control.mutation {
                AbiMutation::WrongMarker => mutated.abi_version = 0,
                AbiMutation::NotReady => {
                    mutated.managed_play_loaded = false;
                    mutated.script_dispatch_ready = false;
                    mutated.data_dispatch_ready = false;
                    mutated.play_dispatch_ready = false;
                }
                AbiMutation::WrongAssemblyProvenance => {
                    mutated.resolved_engine_assembly.role = "gameplay-assembly".to_owned();
                    mutated.resolved_engine_assembly.path =
                        "managed-artifacts/bin/ManagedRuntimeFixture/release/ManagedRuntimeFixture.dll".to_owned();
                    mutated.resolved_engine_assembly.digest =
                        ContentDigest::from_bytes(b"wrong Acacia.Engine assembly");
                }
            }
            let detected = abi::qualify_managed_abi(&mutated);
            if detected != Err(control.detected_as) {
                return Err(format!(
                    "reviewed managed ABI oracle detected control `{}` as {detected:?}; expected {:?}",
                    control.id, control.detected_as
                ));
            }
        }
        self.reviewed_managed.controls_recorded = true;
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct AbiControl {
    id: &'static str,
    mutation: AbiMutation,
    detected_as: abi::ManagedAbiViolation,
}

#[derive(Clone, Copy)]
enum AbiMutation {
    WrongMarker,
    NotReady,
    WrongAssemblyProvenance,
}

fn abi_controls() -> [AbiControl; 3] {
    [
        AbiControl {
            id: "control.managed-abi-marker.wrong-marker",
            mutation: AbiMutation::WrongMarker,
            detected_as: abi::ManagedAbiViolation::WrongMarker,
        },
        AbiControl {
            id: "control.managed-abi-marker.not-ready",
            mutation: AbiMutation::NotReady,
            detected_as: abi::ManagedAbiViolation::NotReady,
        },
        AbiControl {
            id: "control.managed-abi-marker.wrong-assembly-provenance",
            mutation: AbiMutation::WrongAssemblyProvenance,
            detected_as: abi::ManagedAbiViolation::WrongAssemblyProvenance,
        },
    ]
}
