mod oracle;

use std::collections::BTreeSet;

use acacia_input::{
    provider::{MockProvider, RawInputEvent},
    types::{custom_value_type_id, ActionValue},
    ActionId, DeviceId, InputContextDescriptor, InputPollError,
};

use crate::{
    AcceptanceWorld, ObservationId, ObservationUnit, ObservationValue, ObservedObservation,
};
#[cfg(test)]
pub(in crate::scenario) use oracle::{
    action_id, drive_and_project, reviewed_routing_projection, InputProjection, CUSTOM_CONFIG,
    ROUTING_CONFIG,
};
use oracle::{
    jump_event_observation, jump_phase_observation, malformed_projection_observation,
    unrelated_event_count, unrelated_phase_observation, RoutingFrameProjection,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum InputScenario {
    FrameRouting,
    MalformedRollback,
}

impl InputScenario {
    fn parse(value: &str) -> Result<Self, String> {
        match value {
            "runtime-input-frame-routing-001" => Ok(Self::FrameRouting),
            "runtime-input-malformed-rollback-001" => Ok(Self::MalformedRollback),
            other => Err(format!(
                "reviewed input binding does not own scenario `{other}`"
            )),
        }
    }

    const fn given(self) -> ReviewedInputGiven {
        match self {
            Self::FrameRouting => ReviewedInputGiven::NeutralRoutingMap,
            Self::MalformedRollback => ReviewedInputGiven::RecordedCustomProjection,
        }
    }

    const fn action(self) -> ReviewedInputAction {
        match self {
            Self::FrameRouting => ReviewedInputAction::DriveReviewedFrames,
            Self::MalformedRollback => ReviewedInputAction::SubmitMalformedCustomValue,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReviewedInputGiven {
    NeutralRoutingMap,
    RecordedCustomProjection,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReviewedInputAction {
    DriveReviewedFrames,
    SubmitMalformedCustomValue,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReviewedInputAssertion {
    JumpPhases,
    JumpEvents,
    UnrelatedState,
    MalformedError,
    MalformedProjection,
}

#[derive(Debug)]
enum PreparedInput {
    Routing {
        jump: ActionId,
        unrelated: ActionId,
    },
    Malformed {
        action: ActionId,
        type_id: u64,
        valid_schema_hash: u64,
        before: Box<oracle::InputProjection>,
    },
}

#[derive(Debug)]
struct MalformedInputResult {
    error: InputPollError,
    before: oracle::InputProjection,
    after: oracle::InputProjection,
}

#[derive(Debug)]
enum ReviewedInputResult {
    Routing(Vec<RoutingFrameProjection>),
    Malformed(Box<MalformedInputResult>),
}

#[derive(Debug, Default)]
pub(crate) struct ReviewedInputDriver {
    scenario: Option<InputScenario>,
    prepared: Option<PreparedInput>,
    result: Option<ReviewedInputResult>,
    recorded: BTreeSet<String>,
}

impl AcceptanceWorld {
    pub fn prepare_reviewed_input_given(
        &mut self,
        given: ReviewedInputGiven,
    ) -> Result<(), String> {
        if self.reviewed_input.scenario.is_none() {
            let scenario = InputScenario::parse(self.scope.plan().scenario_id().as_str())?;
            self.scope.install_constructed_workspace()?;
            self.reviewed_input.scenario = Some(scenario);
        }
        let scenario = self
            .reviewed_input
            .scenario
            .ok_or_else(|| "reviewed input scenario was not installed".to_owned())?;
        if given != scenario.given() {
            return Err(format!(
                "scenario `{}` received input Given {given:?}; expected {:?}",
                self.scope.plan().scenario_id(),
                scenario.given()
            ));
        }
        if self.reviewed_input.prepared.is_some() {
            return Err("reviewed input Given executed more than once".to_owned());
        }

        let prepared = match given {
            ReviewedInputGiven::NeutralRoutingMap => {
                let adapter = self.scope.input_frame()?;
                adapter.configure_from_toml(oracle::ROUTING_CONFIG)?;
                let mut input = adapter.resource_mut()?;
                input
                    .primary_mut()
                    .context_stack
                    .push(InputContextDescriptor {
                        name: "Gameplay".to_owned(),
                        priority: 0,
                        map: "Gameplay".to_owned(),
                        blocking: acacia_input::InputBlocking::None,
                    })
                    .expect("input context should fit");
                let jump = oracle::action_id(&input, "Gameplay/Jump")?;
                let unrelated = oracle::action_id(&input, "Gameplay/Unrelated")?;
                if input.frame != 0
                    || !input.primary().snapshot_history.is_empty()
                    || !input.primary().pending_action_events.is_empty()
                    || !input.known_device_ids.is_empty()
                {
                    return Err(format!(
                        "reviewed routing input did not begin neutral: frame={}, snapshots={}, \
                         pending_events={}, devices={}",
                        input.frame,
                        input.primary().snapshot_history.len(),
                        input.primary().pending_action_events.len(),
                        input.known_device_ids.len()
                    ));
                }
                PreparedInput::Routing { jump, unrelated }
            }
            ReviewedInputGiven::RecordedCustomProjection => {
                let adapter = self.scope.input_frame()?;
                adapter.configure_from_toml(oracle::CUSTOM_CONFIG)?;
                let mut input = adapter.resource_mut()?;
                input
                    .primary_mut()
                    .context_stack
                    .push(InputContextDescriptor {
                        name: "Debug".to_owned(),
                        priority: 0,
                        map: "Debug".to_owned(),
                        blocking: acacia_input::InputBlocking::None,
                    })
                    .expect("input context should fit");
                let action = oracle::action_id(&input, "Debug/Hand")?;
                let type_id = custom_value_type_id("HandJoint");
                let valid_schema_hash = input.action_maps.custom_value_schema_hash(type_id);
                let before = oracle::InputProjection::capture(&input, action);
                PreparedInput::Malformed {
                    action,
                    type_id,
                    valid_schema_hash,
                    before: Box::new(before),
                }
            }
        };
        self.reviewed_input.prepared = Some(prepared);
        Ok(())
    }

    pub fn execute_reviewed_input_when(
        &mut self,
        action: ReviewedInputAction,
    ) -> Result<(), String> {
        let scenario = self
            .reviewed_input
            .scenario
            .ok_or_else(|| "reviewed input When ran before Given".to_owned())?;
        if action != scenario.action() {
            return Err(format!(
                "scenario `{}` received input action {action:?}; expected {:?}",
                self.scope.plan().scenario_id(),
                scenario.action()
            ));
        }
        if self.reviewed_input.result.is_some() {
            return Err("reviewed input When executed more than once".to_owned());
        }
        let prepared = self
            .reviewed_input
            .prepared
            .take()
            .ok_or_else(|| "reviewed input When has no prepared projection".to_owned())?;
        let result = match (action, prepared) {
            (
                ReviewedInputAction::DriveReviewedFrames,
                PreparedInput::Routing { jump, unrelated },
            ) => {
                let mut input = self.scope.input_frame()?.resource_mut()?;
                let mut frames = Vec::with_capacity(5);
                for held in [&[][..], &["Space"][..], &["Space"][..], &[][..], &[][..]] {
                    frames.push(oracle::drive_and_project(
                        &mut input,
                        held,
                        jump,
                        unrelated,
                        self.scope.input_frame()?.delta_seconds(),
                    )?);
                }
                ReviewedInputResult::Routing(frames)
            }
            (
                ReviewedInputAction::SubmitMalformedCustomValue,
                PreparedInput::Malformed {
                    action,
                    type_id,
                    valid_schema_hash,
                    before,
                },
            ) => {
                let mut provider = MockProvider::new();
                provider.enqueue(RawInputEvent {
                    device_id: DeviceId(7),
                    control_path: "XRController/Left/Joint".to_owned(),
                    value: ActionValue::custom(
                        type_id,
                        valid_schema_hash.wrapping_add(1),
                        [1, 2, 3, 4],
                    ),
                });
                let mut input = self.scope.input_frame()?.resource_mut()?;
                input.set_provider(Box::new(provider));
                input
                    .poll_tick(self.scope.input_frame()?.delta_seconds())
                    .map_err(|error| format!("a malformed raw event failed the poll: {error}"))?;
                let error = input.rejected_events.first().cloned().ok_or_else(|| {
                    "poll_tick accepted the malformed HandJoint schema-hash mismatch".to_owned()
                })?;
                let after = oracle::InputProjection::capture(&input, action);
                ReviewedInputResult::Malformed(Box::new(MalformedInputResult {
                    error,
                    before: *before,
                    after,
                }))
            }
            (action, prepared) => {
                return Err(format!(
                    "reviewed input action {action:?} does not belong to prepared state \
                     {prepared:?}"
                ));
            }
        };
        self.reviewed_input.result = Some(result);
        Ok(())
    }

    pub fn record_reviewed_input_then(
        &mut self,
        assertion: ReviewedInputAssertion,
    ) -> Result<(), String> {
        let observations = self.reviewed_input_observations(assertion)?;
        for (id, unit, value) in observations {
            if !self.reviewed_input.recorded.insert(id.to_owned()) {
                return Err(format!(
                    "reviewed input observation `{id}` was recorded more than once"
                ));
            }
            self.scope.record_observation(ObservedObservation::new(
                ObservationId::parse(id).map_err(|error| error.to_string())?,
                unit,
                value,
            ))?;
        }
        Ok(())
    }

    fn reviewed_input_observations(
        &self,
        assertion: ReviewedInputAssertion,
    ) -> Result<Vec<(&'static str, ObservationUnit, ObservationValue)>, String> {
        let result = self
            .reviewed_input
            .result
            .as_ref()
            .ok_or_else(|| "reviewed input Then ran before When".to_owned())?;
        match (assertion, result) {
            (ReviewedInputAssertion::JumpPhases, ReviewedInputResult::Routing(frames)) => {
                Ok(vec![(
                    "jump.phase-sequence",
                    ObservationUnit::Unitless,
                    ObservationValue::Text(jump_phase_observation(frames)),
                )])
            }
            (ReviewedInputAssertion::JumpEvents, ReviewedInputResult::Routing(frames)) => {
                Ok(vec![(
                    "jump.event-sequence",
                    ObservationUnit::Unitless,
                    ObservationValue::Text(jump_event_observation(frames)),
                )])
            }
            (ReviewedInputAssertion::UnrelatedState, ReviewedInputResult::Routing(frames)) => {
                Ok(vec![
                    (
                        "unrelated.phase-sequence",
                        ObservationUnit::Unitless,
                        ObservationValue::Text(unrelated_phase_observation(frames)),
                    ),
                    (
                        "unrelated.event-count",
                        ObservationUnit::Count,
                        ObservationValue::U64(unrelated_event_count(frames)),
                    ),
                ])
            }
            (ReviewedInputAssertion::MalformedError, ReviewedInputResult::Malformed(result)) => {
                Ok(vec![(
                    "input.error-class",
                    ObservationUnit::Unitless,
                    ObservationValue::Text(result.error.to_string()),
                )])
            }
            (
                ReviewedInputAssertion::MalformedProjection,
                ReviewedInputResult::Malformed(result),
            ) => Ok(vec![(
                "input.projection-digest",
                ObservationUnit::Unitless,
                ObservationValue::Text(malformed_projection_observation(
                    &result.before,
                    &result.after,
                )),
            )]),
            (assertion, result) => Err(format!(
                "reviewed input assertion {assertion:?} does not belong to result {result:?}"
            )),
        }
    }
}
