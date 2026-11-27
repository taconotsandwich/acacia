use super::project::graph_status;
use super::*;
use acacia_core::AssetId;
use acacia_editor::graph_authoring::{GraphEditorSnapshot, GraphImportState};
use acacia_graph::{
    DescriptorKey, DynamicPortPolicy, GraphAssetValue, GraphCapabilities, GraphListValue,
    GraphSchema, GraphSourceDocument, GraphValue, NodeCapabilities, NodeKindDescriptor,
    PropertyChoice, PropertyDescriptor, descriptor,
};
use std::path::PathBuf;
use std::sync::Arc;

const RICH: &[u8] = include_bytes!("../../../../acacia-graph/tests/fixtures/rich.acaciadata");

fn snapshot() -> GraphEditorSnapshot {
    let document = GraphSourceDocument::parse(RICH).unwrap().into_graph();
    GraphEditorSnapshot {
        asset_id: AssetId::from_stable_name("test://graph"),
        source_path: PathBuf::from("assets/graphs/example.acaciadata"),
        source_hash: acacia_asset::hash_bytes(b"hash"),
        revision: 7,
        document,
        schema: None,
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
fn snapshot_projection_gives_the_fields_its_schema_declares_rows_and_room() {
    let mut snapshot = snapshot();
    let node = snapshot.document.nodes[0].clone();
    let height = |snapshot: &GraphEditorSnapshot| {
        project_graph_snapshot(snapshot)
            .unwrap()
            .nodes
            .into_iter()
            .find(|projected| projected.id == node.id)
            .unwrap()
            .rect
            .height
    };
    let bare_height = height(&snapshot);
    let property = |key: &str, label: &str, default_value, choices| PropertyDescriptor {
        reference: descriptor(key).unwrap(),
        display_name: label.to_string(),
        value_type: descriptor("acacia.test.field").unwrap(),
        default_value,
        required: true,
        choices,
        blank: None,
        element: None,
        choice_source: None,
    };
    let kind = NodeKindDescriptor {
        reference: node.kind.clone(),
        version: 1,
        title: "Declared".to_string(),
        category: "Test".to_string(),
        icon: None,
        search_terms: Vec::new(),
        documentation: None,
        ports: Vec::new(),
        properties: vec![
            property(
                "acacia.test.a_gain",
                "Gain",
                Some(GraphValue::F64(0.5)),
                Vec::new(),
            ),
            property(
                "acacia.test.b_mode",
                "Mode",
                None,
                vec![PropertyChoice {
                    value: descriptor("acacia.test.mode.add").unwrap(),
                    display_name: "Add".to_string(),
                }],
            ),
            property("acacia.test.c_note", "Note", None, Vec::new()),
        ],
        capabilities: NodeCapabilities::SELECTABLE,
        dynamic_ports: DynamicPortPolicy::None,
        semantic_parents: Vec::new(),
        view_key: None,
        instance_kind: None,
        ordered_children: false,
    };
    snapshot.schema = Some(Arc::new(GraphSchema {
        settings: Vec::new(),
        variable_types: Vec::new(),
        point_surfaces: Vec::new(),
        domain: snapshot.document.domain.clone(),
        version: 1,
        capabilities: GraphCapabilities::empty(),
        types: Vec::new(),
        edges: Vec::new(),
        nodes: vec![kind],
        templates: Vec::new(),
    }));
    let declared_rows = |snapshot: &GraphEditorSnapshot| {
        project_graph_snapshot(snapshot)
            .unwrap()
            .properties
            .into_iter()
            .filter(|row| row.owner == node.id.uuid() && row.property.starts_with("acacia.test."))
            .map(|row| (row.label, row.control_kind, row.value))
            .collect::<Vec<_>>()
    };

    assert_eq!(
        declared_rows(&snapshot),
        [
            ("Gain".to_string(), "slider", "0.5".to_string()),
            ("Mode".to_string(), "enum", String::new()),
        ]
    );
    assert!(height(&snapshot) > bare_height);

    snapshot.document.nodes[0].properties.insert(
        DescriptorKey::new("acacia.test.b_mode").unwrap(),
        GraphValue::Enum(DescriptorKey::new("acacia.test.mode.add").unwrap()),
    );
    assert_eq!(
        declared_rows(&snapshot)[1],
        ("Mode".to_string(), "enum", "Add".to_string())
    );
}

#[test]
fn snapshot_projection_gives_a_declared_blank_an_empty_row_without_touching_the_document() {
    let mut snapshot = snapshot();
    let node = snapshot.document.nodes[0].clone();
    let document = snapshot.document.clone();
    let element_type = descriptor("acacia.test.step").unwrap();
    let expected = descriptor("acacia.test.clip").unwrap();
    let property = |key: &str, label: &str, blank| PropertyDescriptor {
        reference: descriptor(key).unwrap(),
        display_name: label.to_string(),
        value_type: descriptor("acacia.test.field").unwrap(),
        default_value: None,
        required: true,
        choices: Vec::new(),
        blank: Some(blank),
        element: None,
        choice_source: None,
    };
    let kind = NodeKindDescriptor {
        reference: node.kind.clone(),
        version: 1,
        title: "Declared".to_string(),
        category: "Test".to_string(),
        icon: None,
        search_terms: Vec::new(),
        documentation: None,
        ports: Vec::new(),
        properties: vec![
            property(
                "acacia.test.a_clip",
                "Clip",
                GraphValue::Asset(GraphAssetValue {
                    asset: AssetId::NIL,
                    expected: Some(expected.clone()),
                }),
            ),
            property("acacia.test.b_bone", "Bone", GraphValue::U64(0)),
            property(
                "acacia.test.c_slot",
                "Slot",
                GraphValue::String(String::new()),
            ),
            property(
                "acacia.test.d_steps",
                "Steps",
                GraphValue::List(GraphListValue {
                    element_type,
                    values: Vec::new(),
                }),
            ),
        ],
        capabilities: NodeCapabilities::SELECTABLE,
        dynamic_ports: DynamicPortPolicy::None,
        semantic_parents: Vec::new(),
        view_key: None,
        instance_kind: None,
        ordered_children: false,
    };
    snapshot.schema = Some(Arc::new(GraphSchema {
        settings: Vec::new(),
        variable_types: Vec::new(),
        point_surfaces: Vec::new(),
        domain: snapshot.document.domain.clone(),
        version: 1,
        capabilities: GraphCapabilities::empty(),
        types: Vec::new(),
        edges: Vec::new(),
        nodes: vec![kind],
        templates: Vec::new(),
    }));

    let rows = project_graph_snapshot(&snapshot)
        .unwrap()
        .properties
        .into_iter()
        .filter(|row| row.owner == node.id.uuid() && row.property.starts_with("acacia.test."))
        .collect::<Vec<_>>();
    assert_eq!(
        rows.iter()
            .map(|row| (row.label.as_str(), row.control_kind, row.value.as_str()))
            .collect::<Vec<_>>(),
        [
            ("Clip", "asset", ""),
            ("Bone", "text", ""),
            ("Slot", "text", ""),
            ("Steps", "list", "0"),
        ]
    );
    assert_eq!(rows[0].asset_kind, expected.key.to_string());
    assert_eq!(snapshot.document, document);
}

#[test]
fn graph_status_reports_last_good_retention_on_compile_failure() {
    let mut snapshot = snapshot();
    snapshot.import_state = GraphImportState::Failed("bad edge".to_string());
    let status = graph_status(&snapshot);
    assert!(status.contains("last-good output retained"));
    assert!(status.contains("bad edge"));
}

mod hierarchy;
mod origin;

pub(crate) mod fixture;
