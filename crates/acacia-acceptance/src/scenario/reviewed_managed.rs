mod abi;
mod artifact;
mod field;
mod lifecycle;
mod process;
mod protocol;

use std::collections::BTreeSet;

use acacia_validation::{EvidenceDigest, MutationOutcome, NegativeControlId};

use crate::{
    AcceptanceWorld, FixtureSourceKind, FixtureWorkspace, ObservationId, ObservationUnit,
    ObservationValue, ObservedObservation, ScenarioArtifactSet,
};

#[cfg(test)]
pub(in crate::scenario) use abi::{
    ManagedAbiObservation, ManagedAbiViolation, observe_managed_abi, qualify_managed_abi,
};
#[cfg(test)]
pub(in crate::scenario) use artifact::{
    FieldIdentityArtifact, ManagedExternalFileArtifact, ManagedNegativeControlArtifact,
    ManagedProducerArtifact, ManagedProducerFileArtifact, ManagedTeardownArtifact,
    ManagedWorkerResult,
};
pub(in crate::scenario) use artifact::{
    ManagedClockArtifact, ManagedWorkerArtifact, ManagedWorkerCase,
};
#[cfg(test)]
pub(in crate::scenario) use protocol::{
    EVIDENCE_FILE, PRODUCER_FILES, publish_worker_result, worker_paths,
};
pub(in crate::scenario) use protocol::{
    MANAGED_CLOCK_ENV, RESULT_FILE, WORKER_RESULT_ENV, WORKER_ROOT_ENV, read_strict_result,
    worker_clr_environment,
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
            other => Err(format!(
                "reviewed managed binding does not own scenario `{other}`"
            )),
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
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
    recorded: BTreeSet<String>,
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

    pub fn record_reviewed_managed_then(
        &mut self,
        assertion: ReviewedManagedAssertion,
    ) -> Result<(), String> {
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
        let (required_scenario, ids): (ManagedScenario, &[&str]) = match assertion {
            ReviewedManagedAssertion::AbiMarker => {
                (ManagedScenario::Abi, &["handshake.abi-marker"])
            }
            ReviewedManagedAssertion::SessionReadiness => {
                (ManagedScenario::Abi, &["session.readiness"])
            }
            ReviewedManagedAssertion::EngineAssemblyProvenance => {
                (ManagedScenario::Abi, &["assembly.provenance"])
            }
            ReviewedManagedAssertion::LifecycleTrace => {
                (ManagedScenario::Lifecycle, &["lifecycle.trace"])
            }
            ReviewedManagedAssertion::AttachmentConsumed => {
                (ManagedScenario::Lifecycle, &["attachment.consumed-count"])
            }
            ReviewedManagedAssertion::TeardownOrder => {
                (ManagedScenario::Lifecycle, &["teardown.order"])
            }
            ReviewedManagedAssertion::FieldProjection => (
                ManagedScenario::FieldBoundary,
                &[
                    "script.type-name",
                    "script.type-id",
                    "layout.fingerprint",
                    "layout.blob-size",
                    "layout.blob-alignment",
                    "layout.fixed-fields",
                    "layout.dynamic-fields",
                    "values.managed-health",
                    "values.native-health",
                    "values.managed-speed-bits",
                    "values.native-speed-bits",
                    "values.managed-label",
                    "values.native-label",
                ],
            ),
            ReviewedManagedAssertion::FieldRejectionControls => (
                ManagedScenario::FieldBoundary,
                &["controls.rejection-trace"],
            ),
        };
        if scenario != required_scenario {
            return Err(format!(
                "reviewed managed assertion {assertion:?} does not belong to {scenario:?}"
            ));
        }
        let observations = managed_observations(scenario, &artifact)?;
        self.record_managed_observations(ids, observations)?;
        if assertion == ReviewedManagedAssertion::EngineAssemblyProvenance {
            self.record_managed_abi_controls(&artifact)?;
        }
        Ok(())
    }

    fn record_managed_observations(
        &mut self,
        ids: &[&str],
        observations: Vec<(&'static str, ObservationUnit, ObservationValue)>,
    ) -> Result<(), String> {
        for id in ids {
            let (_, unit, value) = observations
                .iter()
                .find(|(observed_id, _, _)| observed_id == id)
                .cloned()
                .ok_or_else(|| format!("reviewed managed driver did not produce `{id}`"))?;
            if !self.reviewed_managed.recorded.insert((*id).to_owned()) {
                return Err(format!(
                    "reviewed managed observation `{id}` was recorded more than once"
                ));
            }
            self.scope.record_observation(ObservedObservation::new(
                ObservationId::parse(*id).map_err(|error| error.to_string())?,
                unit,
                value,
            ))?;
        }
        Ok(())
    }

    fn record_managed_abi_controls(
        &mut self,
        artifact: &ManagedWorkerArtifact,
    ) -> Result<(), String> {
        if self.reviewed_managed.controls_recorded {
            return Err("reviewed managed ABI controls were recorded more than once".to_owned());
        }
        let baseline = abi::reviewed_control_baseline(artifact).map_err(|violation| {
            format!("construct managed ABI control baseline: {violation:?}")
        })?;
        abi::qualify_managed_abi(&baseline).map_err(|violation| {
            format!("reviewed managed ABI control baseline did not qualify: {violation:?}")
        })?;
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
                        "managed-artifacts/bin/ManagedRuntimeFixture/release/ManagedRuntimeFixture.dll"
                            .to_owned();
                    mutated.resolved_engine_assembly.digest =
                        EvidenceDigest::from_bytes(b"wrong Acacia.Engine assembly");
                }
            }
            let detected = abi::qualify_managed_abi(&mutated);
            if detected != Err(control.detected_as) {
                return Err(format!(
                    "reviewed managed ABI oracle detected control `{}` as {detected:?}; expected {:?}",
                    control.id, control.detected_as
                ));
            }
            let observations = abi::observations(&mutated)
                .into_iter()
                .map(|(id, unit, value)| {
                    Ok(ObservedObservation::new(
                        ObservationId::parse(id).map_err(|error| error.to_string())?,
                        unit,
                        value,
                    ))
                })
                .collect::<Result<Vec<_>, String>>()?;
            self.scope.record_negative_control(
                &NegativeControlId::parse(control.id).map_err(|error| error.to_string())?,
                MutationOutcome::Caught,
                Some(observations),
                ScenarioArtifactSet::default(),
            )?;
        }
        self.reviewed_managed.controls_recorded = true;
        Ok(())
    }
}

fn managed_observations(
    scenario: ManagedScenario,
    artifact: &ManagedWorkerArtifact,
) -> Result<Vec<(&'static str, ObservationUnit, ObservationValue)>, String> {
    match scenario {
        ManagedScenario::Abi => abi::observe_managed_abi(artifact)
            .map(|observation| abi::observations(&observation))
            .map_err(|violation| format!("observe managed ABI result: {violation:?}")),
        ManagedScenario::Lifecycle => {
            lifecycle::observe(artifact).map(|observation| lifecycle::observations(&observation))
        }
        ManagedScenario::FieldBoundary => {
            field::observe(artifact).map(|observation| field::observations(&observation))
        }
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
