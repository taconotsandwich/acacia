use super::*;
use crate::state::{NewNodeParent, NodeDimension};

/// A project whose top-level node `Reusable` has a child `Part`, saved as a
/// node asset, and the asset's path.
fn session_with_node_asset() -> (tempfile::TempDir, std::path::PathBuf, EditorSession, String) {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let (_, root) =
        session.create_node_with_options(Some("Reusable"), NewNodeParent::TopLevel, None, NodeDimension::D3);
    let root = root.expect("root node created");
    let (_, part) =
        session.create_node_with_options(Some("Part"), NewNodeParent::Under(&root), None, NodeDimension::D3);
    part.expect("child node created");
    let (result, path) = session.create_node_asset(&root, "Reusable");
    assert!(result.is_success(), "{result:?}");
    (temp, project_dir, session, path.expect("node asset path"))
}

/// The `Part` member of instance `instance`.
fn part_of(session: &EditorSession, instance: &str) -> String {
    session
        .snapshot()
        .nodes
        .into_iter()
        .find(|node| node.parent_id.as_deref() == Some(instance) && node.name == "Part")
        .expect("the instance holds Part")
        .id
}

fn position(session: &EditorSession, id: &str) -> [f32; 3] {
    session
        .snapshot()
        .nodes
        .iter()
        .find(|node| node.id == id)
        .expect("node shows in the world")
        .position
}

fn is_instance(session: &mut EditorSession, id: &str) -> bool {
    session
        .snapshot()
        .nodes
        .iter()
        .find(|node| node.id == id)
        .is_some_and(|node| node.instance.is_some())
}

/// Creating a node asset is one undo step: undo takes its file to the
/// editor trash and its row out of the asset list, redo brings both back.
#[test]
fn create_node_asset_undoes_and_redoes_its_file() {
    let (_temp, project_dir, mut session, path) = session_with_node_asset();
    let file = project_dir.join(&path);
    let saved = std::fs::read(&file).unwrap();
    let has_row = |session: &EditorSession| session.snapshot().assets.iter().any(|asset| asset.path == path);
    assert!(has_row(&session));

    let undone = session.undo();
    assert!(undone.is_success(), "{undone:?}");
    assert!(!file.exists());
    assert!(!has_row(&session));

    let redone = session.redo();
    assert!(redone.is_success(), "{redone:?}");
    assert_eq!(std::fs::read(&file).unwrap(), saved);
    assert!(has_row(&session));
}

/// Apply writes an instance's overrides into its node asset as one undo
/// step: undo puts back the asset's file, the node asset every instance
/// reads and the instance's overrides; redo applies them again.
#[test]
fn apply_node_asset_overrides_is_one_undo_step() {
    let (_temp, project_dir, mut session, path) = session_with_node_asset();
    let file = project_dir.join(&path);
    let saved = std::fs::read(&file).unwrap();
    let edited = session.instantiate_node_asset(&path, None).unwrap();
    let other = session.instantiate_node_asset(&path, None).unwrap();
    let (edited_part, other_part) = (part_of(&session, &edited), part_of(&session, &other));
    let original = position(&session, &other_part);
    let moved = session.set_node_transform_field(&edited_part, "position", "5, 6, 7");
    assert!(moved.is_success(), "{moved:?}");
    let moved = position(&session, &edited_part);
    assert_ne!(moved, original);

    let applied = session.apply_node_asset_overrides(&edited);
    assert!(applied.is_success(), "{applied:?}");
    let written = std::fs::read(&file).unwrap();
    assert_ne!(written, saved);
    assert_eq!(position(&session, &other_part), moved);

    let undone = session.undo();
    assert!(undone.is_success(), "{undone:?}");
    assert_eq!(std::fs::read(&file).unwrap(), saved);
    assert_eq!(position(&session, &other_part), original);
    assert_eq!(
        position(&session, &edited_part),
        moved,
        "the instance's override is back"
    );

    let redone = session.redo();
    assert!(redone.is_success(), "{redone:?}");
    assert_eq!(std::fs::read(&file).unwrap(), written);
    assert_eq!(position(&session, &other_part), moved);
    assert_eq!(position(&session, &edited_part), moved);
}

/// Unpack is one undo step: undo makes the nodes an instance of the node
/// asset again, overrides and all, and redo unpacks them again.
#[test]
fn unpack_node_instance_is_one_undo_step() {
    let (_temp, _project_dir, mut session, path) = session_with_node_asset();
    let instance = session.instantiate_node_asset(&path, None).unwrap();
    let part = part_of(&session, &instance);
    let moved = session.set_node_transform_field(&part, "position", "5, 6, 7");
    assert!(moved.is_success(), "{moved:?}");
    let moved = position(&session, &part);
    assert!(is_instance(&mut session, &instance));

    let unpacked = session.unpack_node_instance(&instance);
    assert!(unpacked.is_success(), "{unpacked:?}");
    assert!(!is_instance(&mut session, &instance));
    assert_eq!(position(&session, &part), moved);

    let undone = session.undo();
    assert!(undone.is_success(), "{undone:?}");
    assert!(is_instance(&mut session, &instance));
    assert_eq!(position(&session, &part), moved);

    let redone = session.redo();
    assert!(redone.is_success(), "{redone:?}");
    assert!(!is_instance(&mut session, &instance));
    assert_eq!(position(&session, &part), moved);
}
