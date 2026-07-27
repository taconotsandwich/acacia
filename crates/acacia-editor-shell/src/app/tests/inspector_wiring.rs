use std::path::Path;

use acacia_editor::{
    session::{EditorCommandResult, EditorSession},
    state::{NewNodeParent, NodeDimension},
};
use acacia_editor_test_support::{
    run_world_authoring, ObservedNode, WorldAuthoringDriver, WorldAuthoringObservation,
};

struct SessionAuthoringDriver {
    session: EditorSession,
}

impl SessionAuthoringDriver {
    fn new() -> Self {
        Self {
            session: EditorSession::new(),
        }
    }

    fn command(result: EditorCommandResult) -> Result<(), String> {
        if result.is_success() {
            Ok(())
        } else {
            Err(result.message)
        }
    }

    fn observed_node(&self, node_id: &str) -> Result<ObservedNode, String> {
        let snapshot = self.session.snapshot();
        let node = snapshot
            .nodes
            .into_iter()
            .find(|node| node.id == node_id)
            .ok_or_else(|| format!("snapshot did not contain node `{node_id}`"))?;
        Ok(ObservedNode {
            id: node.id,
            name: node.name,
            parent: node.parent_id,
            enabled: node.active,
        })
    }
}

impl WorldAuthoringDriver for SessionAuthoringDriver {
    type Error = String;

    fn create_project(&mut self, path: &Path) -> Result<(), Self::Error> {
        let (mut session, _) =
            EditorSession::create_project(path, None).map_err(|err| err.to_string())?;
        Self::command(session.new_world(None))?;
        self.session = session;
        Ok(())
    }

    fn create_top_level_general_node(&mut self, name: &str) -> Result<String, Self::Error> {
        let (result, node_id) = self.session.create_node_with_options(
            Some(name),
            NewNodeParent::TopLevel,
            None,
            NodeDimension::General,
        );
        Self::command(result)?;
        node_id.ok_or_else(|| "successful node creation returned no node id".to_string())
    }

    fn select_node(&mut self, node_id: &str) -> Result<(), Self::Error> {
        Self::command(self.session.select_node(node_id))
    }

    fn rename_node(&mut self, node_id: &str, name: &str) -> Result<(), Self::Error> {
        Self::command(self.session.rename_node(node_id, name))
    }

    fn set_node_enabled(&mut self, node_id: &str, enabled: bool) -> Result<(), Self::Error> {
        Self::command(self.session.set_node_active(node_id, enabled))
    }

    fn node(&mut self, node_id: &str) -> Result<ObservedNode, Self::Error> {
        self.observed_node(node_id)
    }

    fn active_node(&mut self) -> Result<Option<String>, Self::Error> {
        let active = self.session.snapshot().selected_node_id;
        Ok((!active.is_empty()).then_some(active))
    }

    fn selected_nodes(&mut self) -> Result<Vec<String>, Self::Error> {
        Ok(self.session.snapshot().selected_node_ids)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct IdentityBoundObservation {
    captured: ObservedNode,
    current: ObservedNode,
    active: Option<String>,
    selected: Vec<String>,
}

impl IdentityBoundObservation {
    fn qualifies(&self, captured_id: &str, current_id: &str) -> bool {
        self.captured.id == captured_id
            && self.captured.name == "Captured Edit"
            && !self.captured.enabled
            && self.current.id == current_id
            && self.current.name == "Equal Value"
            && self.current.enabled
            && self.active.as_deref() == Some(current_id)
            && self.selected == [current_id]
    }
}

fn observe_identity_swap(
    driver: &mut SessionAuthoringDriver,
    captured_id: &str,
    current_id: &str,
) -> Result<IdentityBoundObservation, String> {
    Ok(IdentityBoundObservation {
        captured: driver.node(captured_id)?,
        current: driver.node(current_id)?,
        active: driver.active_node()?,
        selected: driver.selected_nodes()?,
    })
}

fn equal_value_nodes(project: &Path) -> Result<(SessionAuthoringDriver, String, String), String> {
    let mut driver = SessionAuthoringDriver::new();
    driver.create_project(project)?;
    let captured = driver.create_top_level_general_node("Equal Value")?;
    let current = driver.create_top_level_general_node("Equal Value")?;
    driver.select_node(&captured)?;
    driver.select_node(&current)?;
    Ok((driver, captured, current))
}

#[test]
fn inspector_authoring_matches_the_shared_world_driver_contract() {
    let temp = tempfile::tempdir().expect("tempdir");
    let mut driver = SessionAuthoringDriver::new();

    let observation = run_world_authoring(&mut driver, &temp.path().join("inspector-authoring"))
        .expect("run inspector authoring behavior");

    assert_eq!(observation, WorldAuthoringObservation::expected());
}

#[test]
fn equal_value_selection_swap_keeps_edits_on_the_captured_identity() {
    let temp = tempfile::tempdir().expect("tempdir");
    let (mut driver, captured, current) =
        equal_value_nodes(&temp.path().join("identity-positive")).expect("create equal nodes");

    driver
        .rename_node(&captured, "Captured Edit")
        .expect("rename captured node");
    driver
        .set_node_enabled(&captured, false)
        .expect("disable captured node");
    let observation =
        observe_identity_swap(&mut driver, &captured, &current).expect("observe correct edit");
    assert!(
        observation.qualifies(&captured, &current),
        "captured edit was routed incorrectly: {observation:?}"
    );

    let (mut misrouted, bad_captured, bad_current) =
        equal_value_nodes(&temp.path().join("identity-negative")).expect("create negative nodes");
    misrouted
        .rename_node(&bad_current, "Captured Edit")
        .expect("execute known-bad live-target rename");
    misrouted
        .set_node_enabled(&bad_current, false)
        .expect("execute known-bad live-target disable");
    let known_bad = observe_identity_swap(&mut misrouted, &bad_captured, &bad_current)
        .expect("observe known-bad edit");
    assert!(
        !known_bad.qualifies(&bad_captured, &bad_current),
        "identity oracle accepted the known-bad live-target routing: {known_bad:?}"
    );
}

#[test]
fn missing_inspector_target_fails_without_mutating_the_live_selection() {
    let temp = tempfile::tempdir().expect("tempdir");
    let (mut driver, captured, current) =
        equal_value_nodes(&temp.path().join("missing-target")).expect("create equal nodes");
    let before = observe_identity_swap(&mut driver, &captured, &current)
        .expect("observe state before rejected edit");

    assert!(driver.rename_node("missing-node", "Wrong Target").is_err());
    assert!(driver.set_node_enabled("missing-node", false).is_err());

    let after = observe_identity_swap(&mut driver, &captured, &current)
        .expect("observe state after rejected edit");
    assert_eq!(after, before);
}
