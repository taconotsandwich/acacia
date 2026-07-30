use std::collections::{BTreeSet, VecDeque};

use acacia_asset::hash_bytes;

use crate::{
    AcceptanceWorld, FixtureSourceKind, FixtureWorkspace, ObservationId, ObservationUnit,
    ObservationValue, ObservedObservation,
};

mod contract;
mod expected;
mod fixture;
mod mixed_dimension;
mod multiple_roots;
mod process;

use contract::{
    CallbackDropZone, CallbackErrorKind, CallbackStatus, HierarchyCallbackObservation,
    NodeDimensionProjection, WorldNodeProjection, WorldProjection,
};

const ORDERED_ROOTS: &str = "Camera, World";
const SUBTREE_UNCHANGED: &str = "equals the recorded original World subtree digest";
const VALIDATION_ERROR: &str = "typed dimension-validation error";
const STATE_UNCHANGED: &str =
    "hierarchy, selection, undo, redo, and world equal their recorded pre-drop projection";
const REVIEWED_DIAGNOSTIC: &str = "exact reviewed public mixed-dimension diagnostic";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ReviewedHierarchyScenario {
    MultipleRoots,
    InvalidDimension,
}

impl ReviewedHierarchyScenario {
    fn from_world(world: &AcceptanceWorld) -> Result<Self, String> {
        let execution = world.scope.plan().execution_id();
        if execution.case_id().is_some() {
            return Err(format!(
                "reviewed hierarchy execution `{execution}` unexpectedly has an Outline case"
            ));
        }
        match execution.scenario_id().as_str() {
            "editor-hierarchy-multiple-roots-001" => Ok(Self::MultipleRoots),
            "editor-hierarchy-invalid-dimension-001" => Ok(Self::InvalidDimension),
            other => Err(format!(
                "reviewed hierarchy binding does not own execution `{other}`"
            )),
        }
    }
}

#[derive(Debug)]
enum ReviewedHierarchyObservation {
    MultipleRoots(HierarchyCallbackObservation),
    InvalidDimension(HierarchyCallbackObservation),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReviewedHierarchyAssertion {
    OrderedRoots,
    WorldSubtree,
    CameraSelection,
    DimensionError,
    RejectedState,
    PublicDiagnostic,
}

#[derive(Debug, Default)]
pub(crate) struct ReviewedHierarchyDriver {
    scenario: Option<ReviewedHierarchyScenario>,
    observation: Option<ReviewedHierarchyObservation>,
    recorded: BTreeSet<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct HierarchyCallbackRequest {
    source_id: String,
    target_id: String,
    drop_zone: CallbackDropZone,
    selected_node_id: Option<String>,
}

impl AcceptanceWorld {
    pub fn prepare_reviewed_multiple_root_hierarchy(&mut self) -> Result<(), String> {
        self.prepare_reviewed_hierarchy(ReviewedHierarchyScenario::MultipleRoots)
    }

    pub fn prepare_reviewed_invalid_dimension_hierarchy(&mut self) -> Result<(), String> {
        self.prepare_reviewed_hierarchy(ReviewedHierarchyScenario::InvalidDimension)
    }

    pub fn execute_reviewed_multiple_root_hierarchy(&mut self) -> Result<(), String> {
        self.execute_reviewed_hierarchy(ReviewedHierarchyScenario::MultipleRoots)
    }

    pub fn execute_reviewed_invalid_dimension_hierarchy(&mut self) -> Result<(), String> {
        self.execute_reviewed_hierarchy(ReviewedHierarchyScenario::InvalidDimension)
    }

    pub fn record_reviewed_hierarchy(
        &mut self,
        assertion: ReviewedHierarchyAssertion,
    ) -> Result<(), String> {
        let observations = match (&self.reviewed_hierarchy.observation, assertion) {
            (
                Some(ReviewedHierarchyObservation::MultipleRoots(observation)),
                ReviewedHierarchyAssertion::OrderedRoots,
            ) => ordered_root_observations(observation),
            (
                Some(ReviewedHierarchyObservation::MultipleRoots(observation)),
                ReviewedHierarchyAssertion::WorldSubtree,
            ) => vec![unitless(
                "world.subtree-digest",
                subtree_observation(observation),
            )],
            (
                Some(ReviewedHierarchyObservation::MultipleRoots(observation)),
                ReviewedHierarchyAssertion::CameraSelection,
            ) => vec![unitless(
                "selection.node-name",
                ObservationValue::Text(observation.after.selection.node_name.clone()),
            )],
            (
                Some(ReviewedHierarchyObservation::InvalidDimension(observation)),
                ReviewedHierarchyAssertion::DimensionError,
            ) => vec![unitless(
                "drop.error-class",
                dimension_error_observation(observation),
            )],
            (
                Some(ReviewedHierarchyObservation::InvalidDimension(observation)),
                ReviewedHierarchyAssertion::RejectedState,
            ) => vec![unitless(
                "editor-state.projection-digest",
                rejected_state_observation(observation),
            )],
            (
                Some(ReviewedHierarchyObservation::InvalidDimension(observation)),
                ReviewedHierarchyAssertion::PublicDiagnostic,
            ) => vec![unitless(
                "ui.diagnostic",
                diagnostic_observation(observation),
            )],
            (None, _) => return Err("reviewed hierarchy Then ran before When".to_owned()),
            _ => {
                return Err(format!(
                    "reviewed hierarchy assertion {assertion:?} does not belong to the active \
                     result"
                ))
            }
        };
        self.record_hierarchy_observations(observations)
    }

    fn prepare_reviewed_hierarchy(
        &mut self,
        expected: ReviewedHierarchyScenario,
    ) -> Result<(), String> {
        if self.reviewed_hierarchy.scenario.is_some()
            || self.reviewed_hierarchy.observation.is_some()
        {
            return Err("reviewed hierarchy Given executed more than once".to_owned());
        }
        let actual = ReviewedHierarchyScenario::from_world(self)?;
        if actual != expected {
            return Err(format!(
                "reviewed hierarchy Given expected {expected:?}, observed {actual:?}"
            ));
        }
        let identity = self
            .scope
            .fixture_identity(FixtureSourceKind::Local, fixture::FIXTURE_NAME)?
            .clone();
        let workspace =
            FixtureWorkspace::copy_from_identity(&identity).map_err(|error| error.to_string())?;
        self.scope.install_fixture(workspace)?;
        self.reviewed_hierarchy.scenario = Some(expected);
        Ok(())
    }

    fn execute_reviewed_hierarchy(
        &mut self,
        expected: ReviewedHierarchyScenario,
    ) -> Result<(), String> {
        let actual = self
            .reviewed_hierarchy
            .scenario
            .ok_or_else(|| "reviewed hierarchy When ran before Given".to_owned())?;
        if actual != expected {
            return Err(format!(
                "reviewed hierarchy When expected {expected:?}, observed {actual:?}"
            ));
        }
        if self.reviewed_hierarchy.observation.is_some() {
            return Err("reviewed hierarchy When executed more than once".to_owned());
        }
        let request = match expected {
            ReviewedHierarchyScenario::MultipleRoots => HierarchyCallbackRequest {
                source_id: fixture::CAMERA_ID.to_owned(),
                target_id: fixture::WORLD_ROOT_ID.to_owned(),
                drop_zone: CallbackDropZone::Before,
                selected_node_id: None,
            },
            ReviewedHierarchyScenario::InvalidDimension => HierarchyCallbackRequest {
                source_id: fixture::SPRITE_ID.to_owned(),
                target_id: fixture::WORLD_ROOT_ID.to_owned(),
                drop_zone: CallbackDropZone::Inside,
                selected_node_id: Some(fixture::SPRITE_ID.to_owned()),
            },
        };
        let observation = process::invoke(&mut self.scope, &request)?;
        self.reviewed_hierarchy.observation = Some(match expected {
            ReviewedHierarchyScenario::MultipleRoots => {
                ReviewedHierarchyObservation::MultipleRoots(observation)
            }
            ReviewedHierarchyScenario::InvalidDimension => {
                ReviewedHierarchyObservation::InvalidDimension(observation)
            }
        });
        Ok(())
    }

    fn record_hierarchy_observations(
        &mut self,
        observations: Vec<(&'static str, ObservationUnit, ObservationValue)>,
    ) -> Result<(), String> {
        for (id, unit, value) in observations {
            if !self.reviewed_hierarchy.recorded.insert(id.to_owned()) {
                return Err(format!(
                    "reviewed hierarchy observation `{id}` was recorded more than once"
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

fn ordered_root_observations(
    observation: &HierarchyCallbackObservation,
) -> Vec<(&'static str, ObservationUnit, ObservationValue)> {
    let mut roots = observation
        .after
        .world
        .nodes
        .iter()
        .filter(|node| {
            matches!(
                node.id.as_str(),
                fixture::CAMERA_ID | fixture::WORLD_ROOT_ID
            ) && node.parent_id.is_none()
                && node.dimension == NodeDimensionProjection::ThreeD
        })
        .collect::<Vec<_>>();
    roots.sort_by_key(|node| node.order);
    let count = roots.len() as u64;
    let order = roots
        .iter()
        .map(|node| node.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    let order = match multiple_roots::qualify_multiple_root_drag(observation) {
        Ok(()) => ObservationValue::Text(ORDERED_ROOTS.to_owned()),
        Err(error) => ObservationValue::Text(format!(
            "observed reviewed root order `{order}`; callback qualification failed: {error}"
        )),
    };
    vec![
        (
            "hierarchy.root-count",
            ObservationUnit::Count,
            ObservationValue::U64(count),
        ),
        ("hierarchy.root-order", ObservationUnit::Unitless, order),
    ]
}

fn subtree_observation(observation: &HierarchyCallbackObservation) -> ObservationValue {
    let result = (|| {
        let before = normalized_world_remainder(&observation.before.world)?;
        let after = normalized_world_remainder(&observation.after.world)?;
        if before != after {
            let before_digest = projection_digest(&before)?;
            let after_digest = projection_digest(&after)?;
            return Err(format!(
                "recorded World subtree digest {before_digest} changed to {after_digest}"
            ));
        }
        Ok(())
    })();
    qualified_text(SUBTREE_UNCHANGED, result)
}

fn normalized_world_remainder(world: &WorldProjection) -> Result<Vec<WorldNodeProjection>, String> {
    if !world
        .nodes
        .iter()
        .any(|node| node.id == fixture::WORLD_ROOT_ID)
    {
        return Err("World root is absent from the callback projection".to_owned());
    }
    let mut ids = BTreeSet::from([fixture::WORLD_ROOT_ID.to_owned()]);
    let mut pending = VecDeque::from([fixture::WORLD_ROOT_ID.to_owned()]);
    while let Some(parent) = pending.pop_front() {
        for node in &world.nodes {
            if node.id != fixture::CAMERA_ID
                && node.parent_id.as_deref() == Some(parent.as_str())
                && ids.insert(node.id.clone())
            {
                pending.push_back(node.id.clone());
            }
        }
    }
    let mut nodes = world
        .nodes
        .iter()
        .filter(|node| ids.contains(&node.id))
        .cloned()
        .collect::<Vec<_>>();
    nodes.sort_by(|left, right| left.id.cmp(&right.id));
    let root = nodes
        .iter_mut()
        .find(|node| node.id == fixture::WORLD_ROOT_ID)
        .ok_or_else(|| "World root disappeared while projecting its subtree".to_owned())?;
    root.order = 0;
    Ok(nodes)
}

fn projection_digest<T: serde::Serialize>(value: &T) -> Result<String, String> {
    serde_json::to_vec(value)
        .map(|bytes| hash_bytes(&bytes).to_string())
        .map_err(|error| format!("serialize independent hierarchy projection: {error}"))
}

fn dimension_error_observation(observation: &HierarchyCallbackObservation) -> ObservationValue {
    let qualifies = observation.command.status == CallbackStatus::Failed
        && observation.command.error_kind == Some(CallbackErrorKind::Validation)
        && [fixture::SPRITE_ID, fixture::WORLD_ROOT_ID, "2D", "3D"]
            .into_iter()
            .all(|required| observation.command.message.contains(required));
    ObservationValue::Text(if qualifies {
        VALIDATION_ERROR.to_owned()
    } else {
        format!(
            "status={:?}; error-kind={:?}; message={:?}",
            observation.command.status, observation.command.error_kind, observation.command.message
        )
    })
}

fn rejected_state_observation(observation: &HierarchyCallbackObservation) -> ObservationValue {
    let before = (
        &observation.before.world,
        &observation.before.selection,
        &observation.before.history,
        &observation.rows_before,
    );
    let after = (
        &observation.after.world,
        &observation.after.selection,
        &observation.after.history,
        &observation.rows_after,
    );
    if before == after {
        ObservationValue::Text(STATE_UNCHANGED.to_owned())
    } else {
        let before_digest =
            projection_digest(&before).unwrap_or_else(|error| format!("unavailable ({error})"));
        let after_digest =
            projection_digest(&after).unwrap_or_else(|error| format!("unavailable ({error})"));
        ObservationValue::Text(format!(
            "pre-drop projection digest={before_digest}; post-drop projection \
             digest={after_digest}"
        ))
    }
}

fn diagnostic_observation(observation: &HierarchyCallbackObservation) -> ObservationValue {
    ObservationValue::Text(
        match mixed_dimension::qualify_mixed_dimension_drop(observation) {
            Ok(_) => REVIEWED_DIAGNOSTIC.to_owned(),
            Err(error) => format!(
                "mixed-dimension callback qualification failed: {error}; diagnostics={:?}",
                observation.appended_diagnostics
            ),
        },
    )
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalized_world_remainder_excludes_the_moved_camera_subtree() {
        let before = expected::initial_state().world;
        let after = expected::moved_camera_state().world;
        assert_eq!(
            normalized_world_remainder(&before).unwrap(),
            normalized_world_remainder(&after).unwrap()
        );
    }
}
