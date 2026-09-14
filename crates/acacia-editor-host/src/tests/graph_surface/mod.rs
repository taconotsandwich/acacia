use super::project::graph_status;
use super::*;
use acacia_core::AssetId;
use acacia_editor::graph_authoring::{GraphEditorSnapshot, GraphImportState};
use acacia_graph::GraphSourceDocument;
use std::path::PathBuf;

const RICH: &[u8] = include_bytes!("../../../../acacia-graph/tests/fixtures/rich.acaciadata");

fn snapshot() -> GraphEditorSnapshot {
    let document = GraphSourceDocument::parse(RICH).unwrap().into_graph();
    GraphEditorSnapshot {
        asset_id: AssetId::from_stable_name("test://graph"),
        source_path: PathBuf::from("assets/graphs/example.acaciadata"),
        source_hash: acacia_asset::hash_bytes(b"hash"),
        revision: 7,
        document,
        view: Default::default(),
        diagnostics: Vec::new(),
        import_state: GraphImportState::Imported,
    }
}

#[test]
fn snapshot_projection_keeps_stable_rows() {
    let snapshot = snapshot();
    let projection = project_graph_snapshot(&snapshot).unwrap();
    assert_eq!(projection.nodes.len(), snapshot.document.nodes.len());
    assert_eq!(projection.ports.len(), 3);
    assert_eq!(projection.wires.len(), snapshot.document.edges.len());
}

#[test]
fn graph_status_reports_last_good_retention_on_compile_failure() {
    let mut snapshot = snapshot();
    snapshot.import_state = GraphImportState::Failed("bad edge".to_string());
    let status = graph_status(&snapshot);
    assert!(status.contains("last-good output retained"));
    assert!(status.contains("bad edge"));
}

mod origin;

pub(crate) mod fixture;
