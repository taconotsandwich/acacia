use std::collections::{BTreeSet, VecDeque};

use crate::{AcceptanceWorld, FixtureSourceKind, FixtureWorkspace, executable_artifact::hash_bytes};

mod contract;
mod expected;
mod fixture;
mod mixed_dimension;
mod multiple_roots;
mod process;

use contract::{
    CallbackDropZone, CallbackErrorKind, CallbackStatus, HierarchyCallbackObservation, NodeDimensionProjection,
    WorldNodeProjection, WorldProjection,
};

const ORDERED_ROOTS: &str = "Camera, World";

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
            other => Err(format!("reviewed hierarchy binding does not own execution `{other}`")),
        }
    }
}

#[derive(Debug)]
enum ReviewedHierarchyObservation {
    MultipleRoots(HierarchyCallbackObservation),
    InvalidDimension(HierarchyCallbackObservation),
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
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
    recorded: BTreeSet<ReviewedHierarchyAssertion>,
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

    pub fn record_reviewed_hierarchy(&mut self, assertion: ReviewedHierarchyAssertion) -> Result<(), String> {
        if !self.reviewed_hierarchy.recorded.insert(assertion) {
            return Err(format!(
                "reviewed hierarchy assertion {assertion:?} was verified more than once"
            ));
        }
        match (&self.reviewed_hierarchy.observation, assertion) {
            (
                Some(ReviewedHierarchyObservation::MultipleRoots(observation)),
                ReviewedHierarchyAssertion::OrderedRoots,
            ) => verify_ordered_roots(observation),
            (
                Some(ReviewedHierarchyObservation::MultipleRoots(observation)),
                ReviewedHierarchyAssertion::WorldSubtree,
            ) => verify_subtree_unchanged(observation),
            (
                Some(ReviewedHierarchyObservation::MultipleRoots(observation)),
                ReviewedHierarchyAssertion::CameraSelection,
            ) => {
                if observation.after.selection.node_name == "Camera" {
                    Ok(())
                } else {
                    Err(format!(
                        "expected Camera selection, observed `{}`",
                        observation.after.selection.node_name
                    ))
                }
            }
            (
                Some(ReviewedHierarchyObservation::InvalidDimension(observation)),
                ReviewedHierarchyAssertion::DimensionError,
            ) => verify_dimension_error(observation),
            (
                Some(ReviewedHierarchyObservation::InvalidDimension(observation)),
                ReviewedHierarchyAssertion::RejectedState,
            ) => verify_rejected_state(observation),
            (
                Some(ReviewedHierarchyObservation::InvalidDimension(observation)),
                ReviewedHierarchyAssertion::PublicDiagnostic,
            ) => verify_diagnostic(observation),
            (None, _) => Err("reviewed hierarchy Then ran before When".to_owned()),
            _ => Err(format!(
                "reviewed hierarchy assertion {assertion:?} does not belong to the active \
                 result"
            )),
        }
    }

    fn prepare_reviewed_hierarchy(&mut self, expected: ReviewedHierarchyScenario) -> Result<(), String> {
        if self.reviewed_hierarchy.scenario.is_some() || self.reviewed_hierarchy.observation.is_some() {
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
        let workspace = FixtureWorkspace::copy_from_identity(&identity).map_err(|error| error.to_string())?;
        self.scope.install_fixture(workspace)?;
        self.reviewed_hierarchy.scenario = Some(expected);
        Ok(())
    }

    fn execute_reviewed_hierarchy(&mut self, expected: ReviewedHierarchyScenario) -> Result<(), String> {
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
            ReviewedHierarchyScenario::MultipleRoots => ReviewedHierarchyObservation::MultipleRoots(observation),
            ReviewedHierarchyScenario::InvalidDimension => ReviewedHierarchyObservation::InvalidDimension(observation),
        });
        Ok(())
    }
}

fn verify_ordered_roots(observation: &HierarchyCallbackObservation) -> Result<(), String> {
    let mut roots = observation
        .after
        .world
        .nodes
        .iter()
        .filter(|node| {
            matches!(node.id.as_str(), fixture::CAMERA_ID | fixture::WORLD_ROOT_ID)
                && node.parent_id.is_none()
                && node.dimension == NodeDimensionProjection::ThreeD
        })
        .collect::<Vec<_>>();
    roots.sort_by_key(|node| node.order);
    let order = roots
        .iter()
        .map(|node| node.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    if roots.len() != 2 || order != ORDERED_ROOTS {
        return Err(format!(
            "expected 2 roots ordered `{ORDERED_ROOTS}`, observed count={} order=`{order}`",
            roots.len()
        ));
    }
    multiple_roots::qualify_multiple_root_drag(observation)
        .map_err(|error| format!("observed reviewed root order `{order}`; callback qualification failed: {error}"))
}

fn verify_subtree_unchanged(observation: &HierarchyCallbackObservation) -> Result<(), String> {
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
}

fn normalized_world_remainder(world: &WorldProjection) -> Result<Vec<WorldNodeProjection>, String> {
    if !world.nodes.iter().any(|node| node.id == fixture::WORLD_ROOT_ID) {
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

fn verify_dimension_error(observation: &HierarchyCallbackObservation) -> Result<(), String> {
    let qualifies = observation.command.status == CallbackStatus::Failed
        && observation.command.error_kind == Some(CallbackErrorKind::Validation)
        && [fixture::SPRITE_ID, fixture::WORLD_ROOT_ID, "2D", "3D"]
            .into_iter()
            .all(|required| observation.command.message.contains(required));
    if qualifies {
        Ok(())
    } else {
        Err(format!(
            "status={:?}; error-kind={:?}; message={:?}",
            observation.command.status, observation.command.error_kind, observation.command.message
        ))
    }
}

fn verify_rejected_state(observation: &HierarchyCallbackObservation) -> Result<(), String> {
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
        Ok(())
    } else {
        let before_digest = projection_digest(&before).unwrap_or_else(|error| format!("unavailable ({error})"));
        let after_digest = projection_digest(&after).unwrap_or_else(|error| format!("unavailable ({error})"));
        Err(format!(
            "pre-drop projection digest={before_digest}; post-drop projection \
             digest={after_digest}"
        ))
    }
}

fn verify_diagnostic(observation: &HierarchyCallbackObservation) -> Result<(), String> {
    mixed_dimension::qualify_mixed_dimension_drop(observation)
        .map(|_| ())
        .map_err(|error| {
            format!(
                "mixed-dimension callback qualification failed: {error}; diagnostics={:?}",
                observation.appended_diagnostics
            )
        })
}

#[cfg(test)]
#[path = "../tests/scenario/reviewed_hierarchy/mod.rs"]
mod tests;
