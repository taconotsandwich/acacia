mod artifact;
pub(in crate::scenario) mod fixture;
mod lifecycle;
#[cfg(test)]
#[path = "../tests/scenario/reviewed_native_scripts/lifecycle_worker/mod.rs"]
pub(in crate::scenario) mod lifecycle_worker;
mod retry;

use std::collections::BTreeSet;

use crate::AcceptanceWorld;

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

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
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
    recorded: BTreeSet<ReviewedNativeScriptAssertion>,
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
            NativeScriptScenario::Lifecycle => NativeScriptExecution::Lifecycle(lifecycle::execute(&mut self.scope)?),
            NativeScriptScenario::AttachmentRetry => NativeScriptExecution::AttachmentRetry(
                retry::exercise_attachment_retry(self.scope.runtime_play_mut()?)?,
            ),
        };
        self.reviewed_native_scripts.execution = Some(execution);
        Ok(())
    }

    pub fn record_reviewed_native_script_then(
        &mut self,
        assertion: ReviewedNativeScriptAssertion,
    ) -> Result<(), String> {
        if !self.reviewed_native_scripts.recorded.insert(assertion) {
            return Err(format!(
                "reviewed native-script assertion {assertion:?} was verified more than once"
            ));
        }
        match assertion {
            ReviewedNativeScriptAssertion::LifecycleTrace => match self.native_lifecycle_execution()? {
                LifecycleExecution::Completed { artifact, .. } => {
                    let trace = lifecycle::completed_trace_observation(artifact);
                    if trace == "Attach, Update(1), Update(2), Destroy" {
                        Ok(())
                    } else {
                        Err(format!("native lifecycle trace `{trace}` mismatched reviewed trace"))
                    }
                }
                LifecycleExecution::ProcessExited { status, diagnostic } => {
                    Err(lifecycle::aborted_trace_observation(*status, diagnostic))
                }
            },
            ReviewedNativeScriptAssertion::ScriptedEntityAbsent => match self.native_lifecycle_execution()? {
                LifecycleExecution::Completed { artifact, .. } => {
                    if artifact.result.scripted_entity_count == 0 {
                        Ok(())
                    } else {
                        Err(format!(
                            "expected 0 surviving scripted entities, observed {}",
                            artifact.result.scripted_entity_count
                        ))
                    }
                }
                LifecycleExecution::ProcessExited { status, diagnostic } => {
                    Err(lifecycle::aborted_trace_observation(*status, diagnostic))
                }
            },
            ReviewedNativeScriptAssertion::NoNativeScriptFailure => match self.native_lifecycle_execution()? {
                LifecycleExecution::Completed {
                    native_script_failure_count,
                    ..
                } => {
                    if *native_script_failure_count == 0 {
                        Ok(())
                    } else {
                        Err(format!(
                            "expected 0 native script failures, observed {native_script_failure_count}"
                        ))
                    }
                }
                LifecycleExecution::ProcessExited { status, diagnostic } => {
                    Err(lifecycle::aborted_trace_observation(*status, diagnostic))
                }
            },
            ReviewedNativeScriptAssertion::AttachmentFailure => {
                let observation = self.attachment_retry_observation()?;
                let count = observation.failure_count();
                let kind = observation.failure_kind();
                if count == 1 && kind == "ColumnNotRegistered" {
                    Ok(())
                } else {
                    Err(format!(
                        "expected 1 ColumnNotRegistered attachment failure, observed count={count}, kind=`{kind}`"
                    ))
                }
            }
            ReviewedNativeScriptAssertion::AttachedInstance => {
                let value = self.attachment_retry_observation()?.attached_count();
                if value == 1 {
                    Ok(())
                } else {
                    Err(format!("expected 1 attached instance, observed {value}"))
                }
            }
            ReviewedNativeScriptAssertion::AttachedInstanceUpdate => {
                let value = self.attachment_retry_observation()?.update_count();
                if value == 1 {
                    Ok(())
                } else {
                    Err(format!(
                        "expected 1 attached instance update after attachment, observed {value}"
                    ))
                }
            }
            ReviewedNativeScriptAssertion::PendingStateTransition => {
                let value = self.attachment_retry_observation()?.pending_transition();
                if value == "present after first failure, consumed only after second-attempt success" {
                    Ok(())
                } else {
                    Err(format!("unexpected pending-state transition: {value}"))
                }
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
}
