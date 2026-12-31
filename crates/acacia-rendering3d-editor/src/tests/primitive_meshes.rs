use super::*;
use acacia_api_desc::{
    ComponentCategory, ComponentClassification, ComponentDescriptor, ComponentDimension, DescriptorKey,
};
use acacia_api_manifest::DescriptorManifest;
use acacia_editor::project::create_project_into_state;
use acacia_editor::session::EditorCommandStatus;
use acacia_editor::state::AssetLifecycleState;

/// A project session whose component manifest carries the two components a
/// primitive mesh node is made of. `create_project` supplies a world but no
/// component manifest (the shell and CLI inject the built-in one at
/// startup). The `TempDir` stays alive with the session, because creating a
/// primitive writes its mesh asset into the project directory.
fn primitive_session() -> (tempfile::TempDir, EditorSession, usize) {
    crate::initialize_editor_registry();
    fn descriptor(key: &str, name: &str) -> ComponentDescriptor {
        acacia_api_desc::component_descriptor!(
            DescriptorKey::new(key).unwrap(),
            name,
            name,
            ComponentCategory::Custom("test".to_string()),
            ComponentClassification::authoring(),
            ComponentDimension::Any,
        )
    }
    let mut manifest = DescriptorManifest::new();
    manifest
        .components
        .push(descriptor("acacia.render3d.MeshFilter", "MeshFilter"));
    manifest
        .components
        .push(descriptor("acacia.render3d.MeshRenderer", "MeshRenderer"));

    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    session.set_component_manifest(manifest);
    let before = session.snapshot().nodes.len();
    (temp, session, before)
}

#[test]
fn create_primitive_mesh_asset_writes_mesh_and_imports() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = EditorState::default();
    let (_, service) = create_project_into_state(&mut state, &project_dir, None).unwrap();

    let (_, (relative_path, asset_id)) = create_primitive_mesh_asset(&service, &mut state, "cube", "Block").unwrap();

    assert_eq!(relative_path, "assets/meshes/Block.mesh");
    assert!(!std::fs::read(project_dir.join(&relative_path)).unwrap().is_empty());
    assert!(state.snapshot().assets.iter().any(|asset| {
        asset.id == asset_id.to_string()
            && asset.path == relative_path
            && asset.kind == "acacia.mesh.mesh"
            && asset.lifecycle_state == AssetLifecycleState::Imported
    }));
}

#[test]
fn session_create_primitive_mesh_node_creates_asset_and_referencing_node() {
    // Finding E9's mesh-primitive track: a bare MeshFilter+MeshRenderer
    // preset would create a node whose Mesh field defaults to empty (no
    // mechanism seeds an AssetRef field from a just-created asset), so it
    // would render invisible. `create_primitive_mesh_node` composes asset
    // creation with a node that already references it.
    let (_temp, mut session, before) = primitive_session();

    let (result, node_id) = session.create_primitive_mesh_node("cube", "Cube");

    assert_eq!(result.status, EditorCommandStatus::Succeeded, "{result:?}");
    let node_id = node_id.expect("composed create returns the new node id");
    assert_eq!(session.snapshot().nodes.len(), before + 1);

    let node = session
        .snapshot()
        .nodes
        .iter()
        .find(|node| node.id == node_id)
        .cloned()
        .unwrap();
    let filter = node
        .components
        .get("MeshFilter")
        .and_then(acacia_binary::Value::as_table)
        .expect("mesh filter component table");
    let mesh_asset_id = filter
        .get("Mesh")
        .and_then(acacia_binary::Value::as_str)
        .expect("Mesh field must be seeded with the created asset id")
        .to_string();

    assert!(
        session
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.id == mesh_asset_id && asset.kind == "acacia.mesh.mesh"),
        "the node's Mesh field must reference an asset that actually exists"
    );
}

#[test]
fn session_create_primitive_mesh_node_fails_without_a_node_when_the_asset_write_fails() {
    let (_temp, mut session, before) = primitive_session();

    // An unsupported shape fails at the asset-creation step; no node should be
    // created (the composed action is not "half done").
    let (result, node_id) = session.create_primitive_mesh_node("dodecahedron", "Weird");

    assert_eq!(result.status, EditorCommandStatus::Failed);
    assert!(node_id.is_none());
    assert_eq!(session.snapshot().nodes.len(), before);
}

#[test]
fn creating_a_primitive_mesh_is_one_undo_step() {
    let (_temp, mut session, _) = primitive_session();
    for shape in ["cube", "sphere", "plane", "capsule"] {
        let template = acacia_editor::session::AssetCreation::Template {
            kind: "primitive-mesh",
            template: shape,
        };
        acacia_editor::session::fixture::assert_creation_is_one_undo_step(&mut session, |session| {
            session.create_and_select_asset(template)
        });
    }
}
