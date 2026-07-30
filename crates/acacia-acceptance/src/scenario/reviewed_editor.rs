use std::collections::BTreeSet;

use crate::{
    AcceptanceWorld, FixtureSourceKind, FixtureWorkspace, ObservationId, ObservationUnit,
    ObservationValue, ObservedObservation,
};

#[cfg(unix)]
mod authoring;
#[cfg(unix)]
mod fixture;
#[cfg(unix)]
mod history;
#[cfg(unix)]
mod ndjson;
#[cfg(unix)]
mod projection;
#[cfg(unix)]
mod protocol;
#[cfg(unix)]
mod save;

const AUTHORING_CASE_MAP: &str = "create-top-level-node=>Gameplay Root top-level 3D node, selection, dirty, history projection; select-camera=>selected Camera projection; rename-camera=>Gameplay Camera projection; disable-camera=>disabled Camera projection; enable-disabled-root=>enabled authored root projection";
const HISTORY_TRACE: &str =
    "renamed projection, exact initial projection after undo, exact renamed projection after redo";
const HISTORY_IDENTITY: &str = "undo and redo report the same nonempty transaction ID";
const SAVED_BYTES: &str =
    "byte-identical to independently reviewed canonical Main Camera world bytes";
const REOPENED_PROJECTION: &str = "exact reviewed Main Camera projection";
const REOPENED_CLEAN: &str = "clear";
const ROUTE_RESPONSES: &str =
    "exact reviewed select Camera, rename Main Camera, enable disabled root responses";
const ROUTE_PROJECTION: &str = "exact reviewed edited project projection";
const ROUTE_PARITY: &str =
    "direct and NDJSON response sequences and final projections are identical";
const MALFORMED_RESPONSE: &str = "InvalidArguments naming the missing name argument";
const MALFORMED_UNCHANGED: &str =
    "world, selection, undo, redo, dirty-state, and disk projections equal their recorded pre-request values";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum EditorAction {
    CreateTopLevelNode,
    SelectCamera,
    RenameCamera,
    DisableCamera,
    EnableDisabledRoot,
}

impl EditorAction {
    fn from_case_id(case_id: &str) -> Result<Self, String> {
        match case_id {
            "create-top-level-node" => Ok(Self::CreateTopLevelNode),
            "select-camera" => Ok(Self::SelectCamera),
            "rename-camera" => Ok(Self::RenameCamera),
            "disable-camera" => Ok(Self::DisableCamera),
            "enable-disabled-root" => Ok(Self::EnableDisabledRoot),
            other => Err(format!(
                "reviewed editor authoring binding does not own case `{other}`"
            )),
        }
    }

    fn from_action_text(action: &str) -> Result<Self, String> {
        match action {
            "create Gameplay Root as a top-level 3D node" => Ok(Self::CreateTopLevelNode),
            "select Camera" => Ok(Self::SelectCamera),
            "rename Camera to Gameplay Camera" => Ok(Self::RenameCamera),
            "disable Camera" => Ok(Self::DisableCamera),
            "enable the authored disabled root" => Ok(Self::EnableDisabledRoot),
            other => Err(format!(
                "reviewed editor authoring binding does not own action `{other}`"
            )),
        }
    }

    fn from_projection_text(projection: &str) -> Result<Self, String> {
        match projection {
            "created Gameplay Root" => Ok(Self::CreateTopLevelNode),
            "selected Camera" => Ok(Self::SelectCamera),
            "renamed Gameplay Camera" => Ok(Self::RenameCamera),
            "disabled Camera" => Ok(Self::DisableCamera),
            "enabled authored root" => Ok(Self::EnableDisabledRoot),
            other => Err(format!(
                "reviewed editor authoring binding does not own projection `{other}`"
            )),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum EditorScenario {
    Authoring(EditorAction),
    History,
    SaveReopen,
    Parity,
    MalformedRollback,
}

impl EditorScenario {
    fn from_world(world: &AcceptanceWorld) -> Result<Self, String> {
        let execution = world.scope.plan().execution_id();
        match execution.scenario_id().as_str() {
            "editor-authoring-action-001" => {
                let case_id = execution
                    .case_id()
                    .ok_or_else(|| "reviewed editor authoring Outline has no case ID".to_owned())?;
                Ok(Self::Authoring(EditorAction::from_case_id(
                    case_id.as_str(),
                )?))
            }
            "editor-history-undo-redo-001" if execution.case_id().is_none() => Ok(Self::History),
            "editor-save-reopen-001" if execution.case_id().is_none() => Ok(Self::SaveReopen),
            "editor-ndjson-parity-001" if execution.case_id().is_none() => Ok(Self::Parity),
            "editor-malformed-route-rollback-001" if execution.case_id().is_none() => {
                Ok(Self::MalformedRollback)
            }
            other => Err(format!(
                "reviewed editor binding does not own execution `{execution}` for scenario \
                 `{other}`"
            )),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReviewedEditorAssertion {
    HistoryTrace,
    HistoryIdentity,
    SavedBytes,
    ReopenedProjection,
    ReopenedClean,
    RouteResponses,
    RouteProjections,
    RouteParity,
    MalformedResponse,
    MalformedUnchanged,
}

#[cfg(unix)]
#[derive(Debug)]
enum EditorState {
    Authoring(authoring::AuthoringState),
    History(history::HistoryState),
    Save(save::SaveState),
    Parity(ndjson::ParityState),
    Malformed(ndjson::MalformedState),
}

#[derive(Debug, Default)]
pub(crate) struct ReviewedEditorDriver {
    #[cfg(unix)]
    scenario: Option<EditorScenario>,
    #[cfg(unix)]
    state: Option<EditorState>,
    recorded: BTreeSet<String>,
}

impl AcceptanceWorld {
    pub fn prepare_reviewed_editor_authoring(&mut self) -> Result<(), String> {
        #[cfg(unix)]
        {
            let scenario = EditorScenario::from_world(self)?;
            if !matches!(scenario, EditorScenario::Authoring(_)) {
                return Err(format!(
                    "reviewed editor authoring Given received {scenario:?}"
                ));
            }
            self.prepare_reviewed_editor(scenario)
        }
        #[cfg(not(unix))]
        {
            Err(unix_execution_error())
        }
    }

    pub fn execute_reviewed_editor_action(&mut self, action: &str) -> Result<(), String> {
        #[cfg(unix)]
        {
            let action = EditorAction::from_action_text(action)?;
            let state = self
                .reviewed_editor
                .state
                .as_mut()
                .ok_or_else(|| "reviewed editor authoring When ran before Given".to_owned())?;
            match state {
                EditorState::Authoring(state) if state.action() == action => {
                    state.execute(&self.scope)
                }
                EditorState::Authoring(state) => Err(format!(
                    "reviewed editor action {action:?} differs from case action {:?}",
                    state.action()
                )),
                other => Err(format!(
                    "reviewed editor authoring action does not belong to state {other:?}"
                )),
            }
        }
        #[cfg(not(unix))]
        {
            let _ = action;
            Err(unix_execution_error())
        }
    }

    pub fn record_reviewed_editor_action_projection(
        &mut self,
        projection: &str,
    ) -> Result<(), String> {
        #[cfg(unix)]
        {
            let projection_action = EditorAction::from_projection_text(projection)?;
            let result = match self.reviewed_editor.state.as_ref() {
                Some(EditorState::Authoring(state)) if state.action() == projection_action => {
                    state.qualify()
                }
                Some(EditorState::Authoring(state)) => Err(format!(
                    "reviewed editor projection {projection_action:?} differs from case action {:?}",
                    state.action()
                )),
                Some(other) => Err(format!(
                    "reviewed editor authoring projection does not belong to state {other:?}"
                )),
                None => Err("reviewed editor authoring Then ran before Given".to_owned()),
            };
            self.record_editor_observations(vec![unitless(
                "authoring.case-map",
                qualified_text(AUTHORING_CASE_MAP, result),
            )])
        }
        #[cfg(not(unix))]
        {
            let _ = projection;
            Err(unix_execution_error())
        }
    }

    pub fn prepare_reviewed_editor_history(&mut self) -> Result<(), String> {
        self.prepare_expected_editor_scenario(EditorScenario::History)
    }

    pub fn execute_reviewed_editor_history(&mut self) -> Result<(), String> {
        #[cfg(unix)]
        {
            match self.reviewed_editor.state.as_mut() {
                Some(EditorState::History(state)) => state.execute(&self.scope),
                Some(other) => Err(format!(
                    "reviewed editor history action does not belong to state {other:?}"
                )),
                None => Err("reviewed editor history When ran before Given".to_owned()),
            }
        }
        #[cfg(not(unix))]
        {
            Err(unix_execution_error())
        }
    }

    pub fn prepare_reviewed_editor_save(&mut self) -> Result<(), String> {
        self.prepare_expected_editor_scenario(EditorScenario::SaveReopen)
    }

    pub fn execute_reviewed_editor_save(&mut self) -> Result<(), String> {
        #[cfg(unix)]
        {
            match self.reviewed_editor.state.as_mut() {
                Some(EditorState::Save(state)) => state.execute(&self.scope),
                Some(other) => Err(format!(
                    "reviewed editor save action does not belong to state {other:?}"
                )),
                None => Err("reviewed editor save When ran before Given".to_owned()),
            }
        }
        #[cfg(not(unix))]
        {
            Err(unix_execution_error())
        }
    }

    pub fn prepare_reviewed_editor_parity(&mut self) -> Result<(), String> {
        self.prepare_expected_editor_scenario(EditorScenario::Parity)
    }

    pub fn prepare_reviewed_editor_request_sequence(&mut self) -> Result<(), String> {
        #[cfg(unix)]
        {
            match self.reviewed_editor.state.as_mut() {
                Some(EditorState::Parity(state)) => state.prepare_sequence(),
                Some(other) => Err(format!(
                    "reviewed editor request sequence does not belong to state {other:?}"
                )),
                None => Err(
                    "reviewed editor request-sequence Given ran before project Given".to_owned(),
                ),
            }
        }
        #[cfg(not(unix))]
        {
            Err(unix_execution_error())
        }
    }

    pub fn execute_reviewed_editor_parity(&mut self) -> Result<(), String> {
        #[cfg(unix)]
        {
            match self.reviewed_editor.state.as_mut() {
                Some(EditorState::Parity(state)) => state.execute(&mut self.scope),
                Some(other) => Err(format!(
                    "reviewed editor parity action does not belong to state {other:?}"
                )),
                None => Err("reviewed editor parity When ran before Given".to_owned()),
            }
        }
        #[cfg(not(unix))]
        {
            Err(unix_execution_error())
        }
    }

    pub fn prepare_reviewed_editor_rollback(&mut self) -> Result<(), String> {
        self.prepare_expected_editor_scenario(EditorScenario::MalformedRollback)
    }

    pub fn execute_reviewed_editor_malformed_request(&mut self) -> Result<(), String> {
        #[cfg(unix)]
        {
            match self.reviewed_editor.state.as_mut() {
                Some(EditorState::Malformed(state)) => state.execute(&mut self.scope),
                Some(other) => Err(format!(
                    "reviewed malformed editor action does not belong to state {other:?}"
                )),
                None => Err("reviewed malformed editor When ran before Given".to_owned()),
            }
        }
        #[cfg(not(unix))]
        {
            Err(unix_execution_error())
        }
    }

    pub fn record_reviewed_editor(
        &mut self,
        assertion: ReviewedEditorAssertion,
    ) -> Result<(), String> {
        #[cfg(unix)]
        {
            let observations = match (assertion, self.reviewed_editor.state.as_ref()) {
                (ReviewedEditorAssertion::HistoryTrace, Some(EditorState::History(state))) => {
                    vec![unitless(
                        "history.transition-trace",
                        qualified_text(HISTORY_TRACE, state.qualify_trace()),
                    )]
                }
                (ReviewedEditorAssertion::HistoryIdentity, Some(EditorState::History(state))) => {
                    vec![unitless(
                        "history.transaction-identity",
                        qualified_text(HISTORY_IDENTITY, state.qualify_identity()),
                    )]
                }
                (ReviewedEditorAssertion::SavedBytes, Some(EditorState::Save(state))) => {
                    vec![unitless(
                        "saved-world.bytes",
                        qualified_text(SAVED_BYTES, state.qualify_saved_bytes()),
                    )]
                }
                (ReviewedEditorAssertion::ReopenedProjection, Some(EditorState::Save(state))) => {
                    vec![unitless(
                        "reopened.semantic-projection",
                        qualified_text(REOPENED_PROJECTION, state.qualify_reopened_projection()),
                    )]
                }
                (ReviewedEditorAssertion::ReopenedClean, Some(EditorState::Save(state))) => {
                    vec![unitless(
                        "reopened.dirty-state",
                        qualified_text(REOPENED_CLEAN, state.qualify_reopened_clean()),
                    )]
                }
                (ReviewedEditorAssertion::RouteResponses, Some(EditorState::Parity(state))) => {
                    vec![
                        unitless(
                            "direct.response-sequence",
                            qualified_text(ROUTE_RESPONSES, state.qualify_direct_responses()),
                        ),
                        unitless(
                            "ndjson.response-sequence",
                            qualified_text(ROUTE_RESPONSES, state.qualify_ndjson_responses()),
                        ),
                    ]
                }
                (ReviewedEditorAssertion::RouteProjections, Some(EditorState::Parity(state))) => {
                    vec![
                        unitless(
                            "direct.final-projection",
                            qualified_text(ROUTE_PROJECTION, state.qualify_direct_projection()),
                        ),
                        unitless(
                            "ndjson.final-projection",
                            qualified_text(ROUTE_PROJECTION, state.qualify_ndjson_projection()),
                        ),
                    ]
                }
                (ReviewedEditorAssertion::RouteParity, Some(EditorState::Parity(state))) => {
                    vec![unitless(
                        "route-parity",
                        qualified_text(ROUTE_PARITY, state.qualify_route_parity()),
                    )]
                }
                (
                    ReviewedEditorAssertion::MalformedResponse,
                    Some(EditorState::Malformed(state)),
                ) => vec![unitless(
                    "route.response",
                    qualified_text(MALFORMED_RESPONSE, state.qualify_response()),
                )],
                (
                    ReviewedEditorAssertion::MalformedUnchanged,
                    Some(EditorState::Malformed(state)),
                ) => vec![unitless(
                    "editor.projection-digests",
                    qualified_text(MALFORMED_UNCHANGED, state.qualify_unchanged()),
                )],
                (_, None) => return Err("reviewed editor Then ran before Given".to_owned()),
                (assertion, Some(state)) => {
                    return Err(format!(
                        "reviewed editor assertion {assertion:?} does not belong to state {state:?}"
                    ))
                }
            };
            self.record_editor_observations(observations)
        }
        #[cfg(not(unix))]
        {
            let _ = assertion;
            Err(unix_execution_error())
        }
    }

    fn prepare_expected_editor_scenario(&mut self, expected: EditorScenario) -> Result<(), String> {
        #[cfg(unix)]
        {
            let actual = EditorScenario::from_world(self)?;
            if actual != expected {
                return Err(format!(
                    "reviewed editor Given expected {expected:?}, observed {actual:?}"
                ));
            }
            self.prepare_reviewed_editor(actual)
        }
        #[cfg(not(unix))]
        {
            let _ = expected;
            Err(unix_execution_error())
        }
    }

    #[cfg(unix)]
    fn prepare_reviewed_editor(&mut self, scenario: EditorScenario) -> Result<(), String> {
        if self.reviewed_editor.scenario.is_some() || self.reviewed_editor.state.is_some() {
            return Err("reviewed editor Given executed more than once".to_owned());
        }
        let identity = self
            .scope
            .fixture_identity(FixtureSourceKind::Local, fixture::FIXTURE_NAME)?
            .clone();
        let workspace =
            FixtureWorkspace::copy_from_identity(&identity).map_err(|error| error.to_string())?;
        self.scope.install_fixture(workspace)?;
        let state = match scenario {
            EditorScenario::Authoring(action) => {
                EditorState::Authoring(authoring::AuthoringState::prepare(&self.scope, action)?)
            }
            EditorScenario::History => {
                EditorState::History(history::HistoryState::prepare(&self.scope)?)
            }
            EditorScenario::SaveReopen => EditorState::Save(save::SaveState::prepare(&self.scope)?),
            EditorScenario::Parity => {
                EditorState::Parity(ndjson::ParityState::prepare(&mut self.scope)?)
            }
            EditorScenario::MalformedRollback => {
                EditorState::Malformed(ndjson::MalformedState::prepare(&mut self.scope)?)
            }
        };
        self.reviewed_editor.scenario = Some(scenario);
        self.reviewed_editor.state = Some(state);
        Ok(())
    }

    #[cfg(unix)]
    fn record_editor_observations(
        &mut self,
        observations: Vec<(&'static str, ObservationUnit, ObservationValue)>,
    ) -> Result<(), String> {
        for (id, unit, value) in observations {
            if !self.reviewed_editor.recorded.insert(id.to_owned()) {
                return Err(format!(
                    "reviewed editor observation `{id}` was recorded more than once"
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
}

fn qualified_text(expected: &str, result: Result<(), String>) -> ObservationValue {
    ObservationValue::Text(match result {
        Ok(()) => expected.to_owned(),
        Err(error) => error,
    })
}

fn unitless(
    id: &'static str,
    value: ObservationValue,
) -> (&'static str, ObservationUnit, ObservationValue) {
    (id, ObservationUnit::Unitless, value)
}

#[cfg(not(unix))]
fn unix_execution_error() -> String {
    "reviewed editor steps executed on a host that cannot install Unix editor adapters".to_owned()
}
