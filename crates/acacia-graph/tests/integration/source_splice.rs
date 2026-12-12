use acacia_core::{PortCapacity, PortDirection};
use acacia_graph::{
    GraphElementId, GraphNode, GraphPort, GraphSourceDocument, GraphSourceEditError, GraphValue, NodeId, PortId,
    descriptor,
};

const RICH: &[u8] = include_bytes!("../fixtures/rich.acaciadata");

fn node(value: &str) -> NodeId {
    value.parse().unwrap()
}

fn port(value: &str) -> PortId {
    value.parse().unwrap()
}

#[test]
fn replacing_one_indexed_block_preserves_every_other_byte() {
    let source = GraphSourceDocument::parse(RICH).unwrap();
    let id = node("22222222-2222-4222-8222-222222222222");
    let span = source.index().nodes[&id].0.clone();
    let original = source.source_text();
    let replacement = original[span.clone()].replace("value = 0.5", "value = 0.75");

    let mut edit = source.edit();
    edit.replace_block(GraphElementId::Node(id), replacement).unwrap();
    let updated = edit.commit().unwrap();

    assert!(updated.source_text().starts_with(&original[..span.start]));
    assert!(updated.source_text().ends_with(&original[span.end..]));
    assert!(updated.source_text().contains("value = 0.75"));
}

#[test]
fn removing_and_appending_an_indexed_edge_reparses() {
    let source = GraphSourceDocument::parse(RICH).unwrap();
    let edge = source.graph().edges[0].id;
    let edge_span = source.index().edges[&edge].0.clone();
    let edge_block = source.source_bytes()[edge_span].to_vec();

    let mut remove = source.edit();
    remove.remove_block(GraphElementId::Edge(edge)).unwrap();
    let without_edge = remove.commit().unwrap();
    assert!(without_edge.graph().edges.is_empty());

    let mut append = without_edge.edit();
    append.append_block(edge_block);
    let restored = append.commit().unwrap();
    assert_eq!(restored.graph().edges.len(), 1);
    assert_eq!(restored.graph().edges[0].id, edge);
}

#[test]
fn overlapping_splices_are_rejected_before_parsing() {
    let source = GraphSourceDocument::parse(RICH).unwrap();
    let id = node("22222222-2222-4222-8222-222222222222");
    let span = source.index().nodes[&id].0.clone();
    let mut edit = source.edit();
    edit.splice(span.clone(), b"replacement".to_vec());
    edit.splice(span.start..span.start + 1, b"x".to_vec());
    assert!(matches!(
        edit.candidate_bytes(),
        Err(GraphSourceEditError::OverlappingSplices)
    ));
}

#[test]
fn invalid_candidate_never_escapes_reparse_and_core_validation() {
    let source = GraphSourceDocument::parse(RICH).unwrap();
    let node = node("22222222-2222-4222-8222-222222222222");
    let primary = port("33333333-3333-4333-8333-333333333333");
    let preview = port("abababab-abab-4bab-8bab-abababababab");
    let mut edit = source.edit();
    edit.remove_block(GraphElementId::Node(node)).unwrap();
    edit.remove_block(GraphElementId::Port(primary)).unwrap();
    edit.remove_block(GraphElementId::Port(preview)).unwrap();

    assert!(matches!(edit.commit(), Err(GraphSourceEditError::InvalidCandidate(_))));
    assert_eq!(source.source_bytes(), RICH);
}

#[test]
fn missing_indexed_element_is_an_explicit_error() {
    let source = GraphSourceDocument::parse(RICH).unwrap();
    let mut edit = source.edit();
    let missing = NodeId::new();
    assert!(matches!(
        edit.remove_block(GraphElementId::Node(missing)),
        Err(GraphSourceEditError::MissingElement(id)) if id == GraphElementId::Node(missing)
    ));
}

#[test]
fn document_change_rewrites_only_changed_node_base_and_preserves_port_bytes() {
    let source = GraphSourceDocument::parse(RICH).unwrap();
    let node_id = node("22222222-2222-4222-8222-222222222222");
    let port_id = port("33333333-3333-4333-8333-333333333333");
    let original_port_span = source.index().ports[&port_id].0.clone();
    let original_port = source.source_text()[original_port_span].to_owned();
    let untouched_edge = source.source_text()[source.index().edges.values().next().unwrap().0.clone()].to_owned();

    let mut candidate = source.graph().clone();
    candidate.node_mut_for_test(node_id).position = [44.0, 72.0];
    let updated = source.apply_document_change(&candidate).unwrap();

    assert_eq!(updated.graph(), &candidate);
    let updated_port_span = updated.index().ports[&port_id].0.clone();
    assert_eq!(&updated.source_text()[updated_port_span], original_port);
    let updated_edge_span = updated.index().edges.values().next().unwrap().0.clone();
    assert_eq!(&updated.source_text()[updated_edge_span], untouched_edge);
    assert_eq!(updated.graph().node(node_id).unwrap().position, [44.0, 72.0]);
}

#[test]
fn document_change_handles_added_and_removed_ports_without_global_formatting() {
    let source = GraphSourceDocument::parse(RICH).unwrap();
    let node_id = node("22222222-2222-4222-8222-222222222222");
    let removed = port("abababab-abab-4bab-8bab-abababababab");
    let added = PortId::new();
    let untouched_note = source.source_text()[source.index().notes.values().next().unwrap().0.clone()].to_owned();

    let mut candidate = source.graph().clone();
    let target = candidate.node_mut_for_test(node_id);
    target.ports.retain(|item| item.id != removed);
    target.ports.push(GraphPort {
        id: added,
        definition: descriptor("acacia.test.port.extra").unwrap(),
        direction: PortDirection::Output,
        data_type: descriptor("acacia.graph.float").unwrap(),
        capacity: PortCapacity::Multi,
        default_value: Some(GraphValue::F64(0.25)),
        order: 9,
        extensions: Default::default(),
    });
    let updated = source.apply_document_change(&candidate).unwrap();

    assert_eq!(updated.graph(), &candidate);
    assert!(!updated.index().ports.contains_key(&removed));
    assert!(updated.index().ports.contains_key(&added));
    let note_span = updated.index().notes.values().next().unwrap().0.clone();
    assert_eq!(&updated.source_text()[note_span], untouched_note);
}

#[test]
fn document_change_adds_and_deletes_whole_nodes_and_incident_data() {
    let source = GraphSourceDocument::parse(RICH).unwrap();
    let removed = node("22222222-2222-4222-8222-222222222222");
    let added = NodeId::new();
    let mut candidate = source.graph().clone();
    candidate.nodes.retain(|item| item.id != removed);
    candidate
        .edges
        .retain(|edge| edge.from.node != removed && edge.to.node != removed);
    for group in &mut candidate.groups {
        group.members.retain(|member| *member != removed);
    }
    candidate.nodes.push(GraphNode {
        id: added,
        kind: descriptor("acacia.test.node.added").unwrap(),
        kind_version: acacia_graph::BUILTIN_NODE_KIND_VERSION,
        position: [640.0, 80.0],
        authored_size: None,
        parent: None,
        order: None,
        properties: Default::default(),
        ports: Vec::new(),
        extensions: Default::default(),
    });

    let updated = source.apply_document_change(&candidate).unwrap();
    assert_eq!(updated.graph(), &candidate);
    assert!(!updated.index().nodes.contains_key(&removed));
    assert!(updated.index().nodes.contains_key(&added));
    assert!(updated.graph().edges.is_empty());
}

#[test]
fn document_change_splices_header_settings_and_extensions() {
    let source = GraphSourceDocument::parse(RICH).unwrap();
    let mut candidate = source.graph().clone();
    let preview = "preview".parse().unwrap();
    candidate.settings.insert(preview, GraphValue::Bool(false));
    candidate
        .settings
        .insert("quality".parse().unwrap(), GraphValue::String("high".to_owned()));
    candidate
        .extensions
        .insert("vendor".to_owned(), toml::Value::String("preserved".to_owned()));

    let updated = source.apply_document_change(&candidate).unwrap();
    assert_eq!(updated.graph(), &candidate);
    assert!(updated.source_text().contains("[settings.preview]"));
    assert!(updated.source_text().contains("[settings.quality]"));
    assert!(updated.source_text().contains("[extensions]"));
}

trait GraphDocumentTestExt {
    fn node_mut_for_test(&mut self, id: NodeId) -> &mut GraphNode;
}

impl GraphDocumentTestExt for acacia_graph::GraphDocument {
    fn node_mut_for_test(&mut self, id: NodeId) -> &mut GraphNode {
        self.nodes.iter_mut().find(|node| node.id == id).unwrap()
    }
}

#[test]
fn first_entries_replace_empty_arrays_without_reformatting_untouched_source() {
    let rich = GraphSourceDocument::parse(RICH).unwrap().into_graph();
    let empty = acacia_graph::GraphDocument::new(rich.id, rich.domain.clone(), rich.domain_version);
    let source = GraphSourceDocument::from_graph(empty).unwrap();
    let text = source
        .source_text()
        .replace("edges = []", "edges = [\n] # preserve edge comment");
    let source = GraphSourceDocument::parse_str(&text).unwrap();
    let mut candidate = rich.clone();
    candidate.settings.clear();
    candidate.extensions.clear();
    let populated = source.apply_document_change(&candidate).unwrap();
    assert_eq!(populated.graph(), &candidate);
    assert!(populated.source_text().contains("# preserve edge comment"));
    let node_only = acacia_graph::GraphDocument {
        nodes: candidate
            .nodes
            .iter()
            .map(|node| GraphNode {
                ports: Vec::new(),
                ..node.clone()
            })
            .collect(),
        edges: Vec::new(),
        ..candidate.clone()
    };
    let source = GraphSourceDocument::from_graph(node_only).unwrap();
    let mut changed = candidate.clone();
    changed.nodes[0].position = [13.0, 27.0];
    let populated = source.apply_document_change(&changed).unwrap();
    assert_eq!(populated.graph(), &changed);
}

#[test]
fn candidate_bytes_rejects_range_extending_past_source_length() {
    let source = GraphSourceDocument::parse(RICH).unwrap();
    let len = source.source_bytes().len();
    let mut edit = source.edit();
    edit.splice(len..len + 1, "x");
    assert!(matches!(
        edit.candidate_bytes(),
        Err(GraphSourceEditError::InvalidRange { start, end, .. }) if start == len && end == len + 1
    ));
}

#[test]
fn document_change_splices_notes_without_rewriting_untouched_nodes() {
    let annotated = std::str::from_utf8(RICH).unwrap().replace(
        "id = \"22222222-2222-4222-8222-222222222222\"",
        "id = \"22222222-2222-4222-8222-222222222222\" # preserve node comment",
    );
    let source = GraphSourceDocument::parse_str(&annotated).unwrap();
    let mut candidate = source.graph().clone();
    candidate.notes[0].text = "Updated note text".to_string();

    let updated = source.apply_document_change(&candidate).unwrap();
    assert_eq!(updated.graph(), &candidate);
    assert!(updated.source_text().contains("Updated note text"));
    assert!(updated.source_text().contains("# preserve node comment"));
}

#[test]
fn document_change_splices_format_version_before_validation() {
    let source = GraphSourceDocument::parse(RICH).unwrap();
    let mut candidate = source.graph().clone();
    candidate.format_version = acacia_graph::GRAPH_FORMAT_VERSION + 1;

    assert!(matches!(
        source.apply_document_change(&candidate),
        Err(acacia_graph::GraphDocumentApplyError::InvalidDocument(_))
    ));
}

#[test]
fn document_change_splices_updated_graph_id() {
    let source = GraphSourceDocument::parse(RICH).unwrap();
    let mut candidate = source.graph().clone();
    candidate.id = acacia_graph::GraphId::new();

    let updated = source.apply_document_change(&candidate).unwrap();
    assert_eq!(updated.graph(), &candidate);
    assert!(updated.source_text().contains(&candidate.id.to_string()));
}
