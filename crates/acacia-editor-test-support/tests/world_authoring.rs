use std::path::{Path, PathBuf};

use acacia_editor_test_support::{
    run_world_authoring, ObservedNode, WorldAuthoringDriver, WorldAuthoringObservation,
    CREATED_NODE_NAME, RENAMED_NODE_NAME,
};

const CREATED_NODE_ID: &str = "node-created";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Operation {
    CreateProject,
    CreateTopLevelGeneralNode,
    SelectNode,
    RenameNode,
    SetNodeEnabled,
    Node,
    ActiveNode,
    SelectedNodes,
}

impl Operation {
    const ALL: [Self; 8] = [
        Self::CreateProject,
        Self::CreateTopLevelGeneralNode,
        Self::SelectNode,
        Self::RenameNode,
        Self::SetNodeEnabled,
        Self::Node,
        Self::ActiveNode,
        Self::SelectedNodes,
    ];
}

#[derive(Debug, Eq, PartialEq)]
struct TestDriverError(Operation);

#[derive(Clone, Debug, Eq, PartialEq)]
enum RecordedCall {
    CreateProject(PathBuf),
    CreateTopLevelGeneralNode(String),
    SelectNode(String),
    RenameNode { node_id: String, name: String },
    SetNodeEnabled { node_id: String, enabled: bool },
    Node(String),
    ActiveNode,
    SelectedNodes,
}

struct RecordingDriver {
    calls: Vec<RecordedCall>,
    failure: Option<Operation>,
    observed_node: ObservedNode,
    active_node: Option<String>,
    selected_nodes: Vec<String>,
}

impl RecordingDriver {
    fn successful() -> Self {
        Self {
            calls: Vec::new(),
            failure: None,
            observed_node: ObservedNode {
                id: CREATED_NODE_ID.to_owned(),
                name: RENAMED_NODE_NAME.to_owned(),
                parent: None,
                enabled: false,
            },
            active_node: Some(CREATED_NODE_ID.to_owned()),
            selected_nodes: vec![CREATED_NODE_ID.to_owned()],
        }
    }

    fn failing_at(mut self, operation: Operation) -> Self {
        self.failure = Some(operation);
        self
    }

    fn observing(
        mut self,
        observed_node: ObservedNode,
        active_node: Option<String>,
        selected_nodes: Vec<String>,
    ) -> Self {
        self.observed_node = observed_node;
        self.active_node = active_node;
        self.selected_nodes = selected_nodes;
        self
    }

    fn record(&mut self, operation: Operation, call: RecordedCall) -> Result<(), TestDriverError> {
        self.calls.push(call);
        if self.failure == Some(operation) {
            return Err(TestDriverError(operation));
        }
        Ok(())
    }
}

impl WorldAuthoringDriver for RecordingDriver {
    type Error = TestDriverError;

    fn create_project(&mut self, path: &Path) -> Result<(), Self::Error> {
        self.record(
            Operation::CreateProject,
            RecordedCall::CreateProject(path.to_path_buf()),
        )
    }

    fn create_top_level_general_node(&mut self, name: &str) -> Result<String, Self::Error> {
        self.record(
            Operation::CreateTopLevelGeneralNode,
            RecordedCall::CreateTopLevelGeneralNode(name.to_owned()),
        )?;
        Ok(CREATED_NODE_ID.to_owned())
    }

    fn select_node(&mut self, node_id: &str) -> Result<(), Self::Error> {
        self.record(
            Operation::SelectNode,
            RecordedCall::SelectNode(node_id.to_owned()),
        )
    }

    fn rename_node(&mut self, node_id: &str, name: &str) -> Result<(), Self::Error> {
        self.record(
            Operation::RenameNode,
            RecordedCall::RenameNode {
                node_id: node_id.to_owned(),
                name: name.to_owned(),
            },
        )
    }

    fn set_node_enabled(&mut self, node_id: &str, enabled: bool) -> Result<(), Self::Error> {
        self.record(
            Operation::SetNodeEnabled,
            RecordedCall::SetNodeEnabled {
                node_id: node_id.to_owned(),
                enabled,
            },
        )
    }

    fn node(&mut self, node_id: &str) -> Result<ObservedNode, Self::Error> {
        self.record(Operation::Node, RecordedCall::Node(node_id.to_owned()))?;
        Ok(self.observed_node.clone())
    }

    fn active_node(&mut self) -> Result<Option<String>, Self::Error> {
        self.record(Operation::ActiveNode, RecordedCall::ActiveNode)?;
        Ok(self.active_node.clone())
    }

    fn selected_nodes(&mut self) -> Result<Vec<String>, Self::Error> {
        self.record(Operation::SelectedNodes, RecordedCall::SelectedNodes)?;
        Ok(self.selected_nodes.clone())
    }
}

fn expected_calls(project_path: &Path) -> Vec<RecordedCall> {
    vec![
        RecordedCall::CreateProject(project_path.to_path_buf()),
        RecordedCall::CreateTopLevelGeneralNode(CREATED_NODE_NAME.to_owned()),
        RecordedCall::SelectNode(CREATED_NODE_ID.to_owned()),
        RecordedCall::RenameNode {
            node_id: CREATED_NODE_ID.to_owned(),
            name: RENAMED_NODE_NAME.to_owned(),
        },
        RecordedCall::SetNodeEnabled {
            node_id: CREATED_NODE_ID.to_owned(),
            enabled: false,
        },
        RecordedCall::Node(CREATED_NODE_ID.to_owned()),
        RecordedCall::ActiveNode,
        RecordedCall::SelectedNodes,
    ]
}

#[test]
fn run_world_authoring_records_semantic_call_order_and_arguments() {
    let project_path = PathBuf::from("projects/editor-parity");
    let mut driver = RecordingDriver::successful();

    let observation = run_world_authoring(&mut driver, &project_path).unwrap();

    assert_eq!(observation, WorldAuthoringObservation::expected());
    assert_eq!(driver.calls, expected_calls(&project_path));
}

#[test]
fn run_world_authoring_derives_flags_from_observed_driver_data() {
    let project_path = PathBuf::from("projects/observed-state");
    let mut driver = RecordingDriver::successful().observing(
        ObservedNode {
            id: "different-node".to_owned(),
            name: RENAMED_NODE_NAME.to_owned(),
            parent: Some("parent-node".to_owned()),
            enabled: false,
        },
        Some(CREATED_NODE_ID.to_owned()),
        vec![CREATED_NODE_ID.to_owned(), "sibling-node".to_owned()],
    );

    let observation = run_world_authoring(&mut driver, &project_path).unwrap();

    assert_eq!(
        observation,
        WorldAuthoringObservation {
            renamed: false,
            disabled: true,
            top_level: false,
            active_is_created: true,
            selection_is_created_only: false,
        }
    );
    assert_eq!(driver.calls, expected_calls(&project_path));
}

#[test]
fn run_world_authoring_propagates_each_driver_error_and_stops() {
    let project_path = PathBuf::from("projects/failing-driver");
    let expected = expected_calls(&project_path);

    for (failed_call_index, operation) in Operation::ALL.into_iter().enumerate() {
        let mut driver = RecordingDriver::successful().failing_at(operation);

        let result = run_world_authoring(&mut driver, &project_path);

        assert_eq!(result, Err(TestDriverError(operation)));
        assert_eq!(
            driver.calls.as_slice(),
            &expected[..=failed_call_index],
            "driver should stop after {operation:?}"
        );
    }
}
