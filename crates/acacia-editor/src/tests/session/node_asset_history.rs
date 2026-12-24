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
