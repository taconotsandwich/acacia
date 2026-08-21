mod artifact;
pub(in crate::scenario) mod fixture;
mod lifecycle;
#[cfg(test)]
#[path = "../tests/scenario/reviewed_native_scripts/lifecycle_worker/mod.rs"]
pub(in crate::scenario) mod lifecycle_worker;
mod retry;

use std::collections::BTreeSet;

use crate::{
    AcceptanceWorld, ObservationId, ObservationUnit, ObservationValue, ObservedObservation,
};

use self::{lifecycle::LifecycleExecution, retry::AttachmentRetryObservation};
#[cfg(test)]
pub(in crate::scenario) use retry::exercise_attachment_retry;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum NativeScriptScenario {
    Lifecycle,
    AttachmentRetry,
}

impl NativeScriptScenario {
    fn parse(value: &str) -> Result<Self, String> {
        match value {
            "runtime-native-script-lifecycle-001" => Ok(Self::Lifecycle),
            "runtime-native-attachment-retry-001" => Ok(Self::AttachmentRetry),
            other => Err(format!(
                "reviewed native-script binding does not own scenario `{other}`"
            )),
        }
    }

    const fn expected_given_count(self) -> u8 {
        match self {
            Self::Lifecycle => 1,
            Self::AttachmentRetry => 2,
        }
    }
}

#[derive(Debug)]
enum NativeScriptExecution {
    Lifecycle(LifecycleExecution),
    AttachmentRetry(AttachmentRetryObservation),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReviewedNativeScriptAssertion {
    LifecycleTrace,
    ScriptedEntityAbsent,
    NoNativeScriptFailure,
    AttachmentFailure,
    AttachedInstance,
    AttachedInstanceUpdate,
    PendingStateTransition,
}

#[derive(Debug, Default)]
pub(crate) struct ReviewedNativeScriptDriver {
    scenario: Option<NativeScriptScenario>,
    given_count: u8,
    execution: Option<NativeScriptExecution>,
    recorded: BTreeSet<String>,
}

impl AcceptanceWorld {
    pub fn prepare_reviewed_native_script_given(&mut self) -> Result<(), String> {
        if self.reviewed_native_scripts.scenario.is_none() {
            let scenario = NativeScriptScenario::parse(self.scope.plan().scenario_id().as_str())?;
            self.scope.install_constructed_workspace()?;
            if scenario == NativeScriptScenario::Lifecycle {
                lifecycle::prepare(&self.scope)?;
            }
            self.reviewed_native_scripts.scenario = Some(scenario);
        }
        let scenario = self
            .reviewed_native_scripts
            .scenario
            .ok_or_else(|| "reviewed native-script scenario was not installed".to_owned())?;
        self.reviewed_native_scripts.given_count = self
            .reviewed_native_scripts
            .given_count
            .checked_add(1)
            .ok_or_else(|| "reviewed native-script Given count overflowed".to_owned())?;
        if self.reviewed_native_scripts.given_count > scenario.expected_given_count() {
            return Err(format!(
                "scenario `{}` received more reviewed native-script Given steps than its closed \
                 contract",
                self.scope.plan().scenario_id()
            ));
        }
        Ok(())
    }

    pub fn execute_reviewed_native_script_when(&mut self) -> Result<(), String> {
        let scenario = self
            .reviewed_native_scripts
            .scenario
            .ok_or_else(|| "reviewed native-script When ran before Given".to_owned())?;
        if self.reviewed_native_scripts.given_count != scenario.expected_given_count() {
            return Err(format!(
                "scenario `{}` executed after {} native-script Given steps; expected {}",
                self.scope.plan().scenario_id(),
                self.reviewed_native_scripts.given_count,
                scenario.expected_given_count()
            ));
        }
        if self.reviewed_native_scripts.execution.is_some() {
            return Err("reviewed native-script When executed more than once".to_owned());
        }
        let execution = match scenario {
            NativeScriptScenario::Lifecycle => {
                NativeScriptExecution::Lifecycle(lifecycle::execute(&mut self.scope)?)
            }
            NativeScriptScenario::AttachmentRetry => {
                let probe_path = self
                    .scope
                    .native_ffi_fixture()?
                    .identity()?
                    .probe_hosted_path;
                NativeScriptExecution::AttachmentRetry(retry::exercise_attachment_retry(
                    self.scope.runtime_play_mut()?,
                    &probe_path,
                )?)
            }
        };
        self.reviewed_native_scripts.execution = Some(execution);
        Ok(())
    }

    pub fn record_reviewed_native_script_then(
        &mut self,
        assertion: ReviewedNativeScriptAssertion,
    ) -> Result<(), String> {
        match assertion {
            ReviewedNativeScriptAssertion::LifecycleTrace => {
                let value = match self.native_lifecycle_execution()? {
                    LifecycleExecution::Completed { artifact, .. } => {
                        lifecycle::completed_trace_observation(artifact)
                    }
                    LifecycleExecution::ProcessExited { status, diagnostic } => {
                        lifecycle::aborted_trace_observation(*status, diagnostic)
                    }
                };
                self.record_native_script_observation(
                    "native.trace",
                    ObservationUnit::Unitless,
                    ObservationValue::Text(value),
                )
            }
            ReviewedNativeScriptAssertion::ScriptedEntityAbsent => {
                let LifecycleExecution::Completed { artifact, .. } =
                    self.native_lifecycle_execution()?
                else {
                    return Ok(());
                };
                self.record_native_script_observation(
                    "scripted-entity.count",
                    ObservationUnit::Count,
                    ObservationValue::U64(artifact.result.scripted_entity_count),
                )
            }
            ReviewedNativeScriptAssertion::NoNativeScriptFailure => {
                let LifecycleExecution::Completed {
                    native_script_failure_count,
                    ..
                } = self.native_lifecycle_execution()?
                else {
                    return Ok(());
                };
                self.record_native_script_observation(
                    "native-script-failure.count",
                    ObservationUnit::Count,
                    ObservationValue::U64(*native_script_failure_count),
                )
            }
            ReviewedNativeScriptAssertion::AttachmentFailure => {
                let observation = self.attachment_retry_observation()?;
                let count = observation.failure_count();
                let kind = observation.failure_kind();
                self.record_native_script_observation(
                    "attachment-failure.count",
                    ObservationUnit::Count,
                    ObservationValue::U64(count),
                )?;
                self.record_native_script_observation(
                    "attachment-failure.kind",
                    ObservationUnit::Unitless,
                    ObservationValue::Text(kind),
                )
            }
            ReviewedNativeScriptAssertion::AttachedInstance => {
                let value = self.attachment_retry_observation()?.attached_count();
                self.record_native_script_observation(
                    "attached-instance.count",
                    ObservationUnit::Count,
                    ObservationValue::U64(value),
                )
            }
            ReviewedNativeScriptAssertion::AttachedInstanceUpdate => {
                let value = self.attachment_retry_observation()?.update_count();
                self.record_native_script_observation(
                    "attached-instance.update-count",
                    ObservationUnit::Count,
                    ObservationValue::U64(value),
                )
            }
            ReviewedNativeScriptAssertion::PendingStateTransition => {
                let value = self.attachment_retry_observation()?.pending_transition();
                self.record_native_script_observation(
                    "pending-state.transition",
                    ObservationUnit::Unitless,
                    ObservationValue::Text(value),
                )
            }
        }
    }

    fn native_lifecycle_execution(&self) -> Result<&LifecycleExecution, String> {
        match self.reviewed_native_scripts.execution.as_ref() {
            Some(NativeScriptExecution::Lifecycle(execution)) => Ok(execution),
            Some(NativeScriptExecution::AttachmentRetry(_)) => {
                Err("native lifecycle Then ran for the attachment-retry scenario".to_owned())
            }
            None => Err("reviewed native lifecycle Then ran before When".to_owned()),
        }
    }

    fn attachment_retry_observation(&self) -> Result<&AttachmentRetryObservation, String> {
        match self.reviewed_native_scripts.execution.as_ref() {
            Some(NativeScriptExecution::AttachmentRetry(observation)) => Ok(observation),
            Some(NativeScriptExecution::Lifecycle(_)) => {
                Err("attachment-retry Then ran for the lifecycle scenario".to_owned())
            }
            None => Err("reviewed attachment-retry Then ran before When".to_owned()),
        }
    }

    fn record_native_script_observation(
        &mut self,
        id: &str,
        unit: ObservationUnit,
        value: ObservationValue,
    ) -> Result<(), String> {
        if !self.reviewed_native_scripts.recorded.insert(id.to_owned()) {
            return Err(format!(
                "reviewed native-script observation `{id}` was recorded more than once"
            ));
        }
        self.scope.record_observation(ObservedObservation::new(
            ObservationId::parse(id).map_err(|error| error.to_string())?,
            unit,
            value,
        ))
    }
}
