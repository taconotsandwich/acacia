use std::{collections::BTreeMap, path::Path};

use acacia_editor_play::PlayError;
use acacia_node::{NodeData, NodeFile, NodeHeader, NodeSettings, NODE_FILE_FORMAT};
use acacia_script_rs::NodeRef;
use uuid::Uuid;

pub(super) fn empty() -> NodeFile {
    NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: "TestFixture".to_owned(),
            format_version: NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: vec![general_node("TestRoot", Uuid::new_v4()).expect("valid general test root")],
    }
}

pub(super) fn load(project_root: &Path, path: &str) -> Result<NodeFile, PlayError> {
    if path.is_empty() {
        return Ok(empty());
    }
    let project_root = project_root
        .canonicalize()
        .map_err(|error| PlayError::backend(error.to_string()))?;
    let path = project_root
        .join(path)
        .canonicalize()
        .map_err(|error| PlayError::backend(format!("resolve test fixture {path}: {error}")))?;
    if !path.starts_with(&project_root) {
        return Err(PlayError::backend(
            "test fixture must belong to the project",
        ));
    }
    let text = std::fs::read_to_string(&path)
        .map_err(|error| PlayError::backend(format!("read fixture {}: {error}", path.display())))?;
    toml::from_str(&text)
        .map_err(|error| PlayError::backend(format!("parse fixture {}: {error}", path.display())))
}

pub(super) fn aliases(world: &NodeFile) -> BTreeMap<String, NodeRef> {
    acacia_test::fixture_aliases(
        world
            .nodes
            .iter()
            .map(|node| (node.id, node.name.to_string())),
    )
    .into_iter()
    .map(|(alias, id)| (alias, NodeRef::from_uuid(id)))
    .collect()
}

pub(super) fn append_driver(world: &mut NodeFile) -> Result<(), PlayError> {
    let mut driver = general_node("AcaciaTestDriver", Uuid::new_v4())?;
    driver.scripts.insert(
        acacia_test::native::NATIVE_TEST_DRIVER_NAME.to_owned(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    world.nodes.push(driver);
    Ok(())
}

fn general_node(name: &str, id: Uuid) -> Result<NodeData, PlayError> {
    serde_json::from_value(serde_json::json!({"id": id, "name": name, "dimension": "general"}))
        .map_err(|error| PlayError::backend(format!("construct test node: {error}")))
}
