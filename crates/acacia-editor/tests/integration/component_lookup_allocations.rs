use acacia_api_desc::{
    ComponentCategory, ComponentClassification, ComponentDimension, DescriptorKey, DescriptorValue, FieldDescriptor,
    FieldType,
};
use acacia_api_manifest::DescriptorManifest;
use acacia_editor::state::{EditorState, Node, NodeDimension, ScriptBehaviorEntry};

use crate::count_allocations;

const CAMERA_KEY: &str = "acacia.render3d.Camera3D";
const RUST_TURRET_KEY: &str = "script://Rust/game::RustTurret";

fn populated_snapshot() -> acacia_editor::state::EditorPanelSnapshot {
    let mut manifest = DescriptorManifest::default();
    for index in 0..32 {
        let key = format!("acacia.test.Component{index}");
        let name = format!("Component{index}");
        manifest.components.push(acacia_api_desc::component_descriptor!(
            DescriptorKey::new(&key).unwrap(),
            &name,
            &name,
            ComponentCategory::Custom("test".to_string()),
            ComponentClassification::authoring(),
            ComponentDimension::Any,
        ));
    }
    let mut camera = acacia_api_desc::component_descriptor!(
        DescriptorKey::new(CAMERA_KEY).unwrap(),
        "Camera3D",
        "Camera 3D",
        ComponentCategory::Custom("rendering".to_string()),
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    let mut near = FieldDescriptor::new("near", FieldType::F32);
    near.default_value = Some(DescriptorValue(serde_json::json!(0.25)));
    let mut far = FieldDescriptor::new("far", FieldType::F32);
    far.default_value = Some(DescriptorValue(serde_json::json!(250.0)));
    camera.fields = vec![near, far];
    manifest.components.push(camera);

    let mut rust_turret =
        ScriptBehaviorEntry::managed("game::RustTurret", "RustTurret", 2, 0, NodeDimension::General).unwrap();
    rust_turret.descriptor.key = DescriptorKey::new(RUST_TURRET_KEY).unwrap();
    let mut range = FieldDescriptor::new("range", FieldType::F32);
    range.default_value = Some(DescriptorValue(serde_json::json!(7.5)));
    rust_turret.descriptor.fields = vec![range];

    let mut state = EditorState::default();
    state.set_component_manifest(manifest);
    state.set_script_behavior_manifest(vec![rust_turret], None);

    let mut nodes: Vec<Node> = (0..100)
        .map(|index| Node::new(format!("plain-{index}"), format!("Plain {index}")))
        .collect();
    let mut camera_node = Node::new("cam", "Camera");
    camera_node.components.insert(
        "Camera3D".to_owned(),
        acacia_binary::Value::Table(
            [("far".to_owned(), acacia_binary::Value::Float(120.0))]
                .into_iter()
                .collect(),
        ),
    );
    let mut turret_node = Node::new("turret", "Turret");
    turret_node.scripts.insert(
        "game::RustTurret".to_owned(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    nodes.push(camera_node);
    nodes.push(turret_node);
    state.set_nodes(nodes);
    state.snapshot()
}

#[test]
fn component_values_lookup_does_not_allocate_for_nodes_without_the_component() {
    let snapshot = populated_snapshot();
    let plain_nodes = &snapshot.nodes[..100];
    let camera_node = &snapshot.nodes[100];
    let turret_node = &snapshot.nodes[101];

    let (camera_allocs, camera_hits) = count_allocations(|| {
        let lookup = snapshot.component_values_lookup(CAMERA_KEY);
        plain_nodes.iter().filter_map(|node| lookup.values_for(node)).count()
    });
    assert_eq!(camera_hits, 0);
    assert_eq!(camera_allocs, 0, "nodes without Camera3D must cost zero allocations");

    let (turret_allocs, turret_hits) = count_allocations(|| {
        let lookup = snapshot.component_values_lookup(RUST_TURRET_KEY);
        plain_nodes.iter().filter_map(|node| lookup.values_for(node)).count()
    });
    assert_eq!(turret_hits, 0);
    assert_eq!(turret_allocs, 0, "nodes without RustTurret must cost zero allocations");

    let (unmanifested_allocs, unmanifested_hits) = count_allocations(|| {
        let lookup = snapshot.component_values_lookup("Game.Unmanifested");
        plain_nodes.iter().filter_map(|node| lookup.values_for(node)).count()
    });
    assert_eq!(unmanifested_hits, 0);
    assert_eq!(
        unmanifested_allocs, 0,
        "nodes without an unmanifested script must cost zero allocations"
    );

    let camera_lookup = snapshot.component_values_lookup(CAMERA_KEY);
    let camera_values = camera_lookup.values_for(camera_node).expect("Camera3D values");
    assert_eq!(camera_values.get("near"), Some(&acacia_binary::Value::Float(0.25)));
    assert_eq!(camera_values.get("far"), Some(&acacia_binary::Value::Float(120.0)));

    let turret_lookup = snapshot.component_values_lookup(RUST_TURRET_KEY);
    let turret_values = turret_lookup.values_for(turret_node).expect("RustTurret values");
    assert_eq!(turret_values.get("range"), Some(&acacia_binary::Value::Float(7.5)));
}
