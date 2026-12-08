use acacia_graph::{GRAPH_FORMAT_VERSION, GRAPH_SCHEMA, GraphId, GraphSourceDocument, GraphSourceError};

const MINIMAL: &[u8] = include_bytes!("../fixtures/minimal.acaciadata");
const RICH: &[u8] = include_bytes!("../fixtures/rich.acaciadata");
const UNKNOWN: &[u8] = include_bytes!("../fixtures/unknown.acaciadata");
const CORRUPT: &[u8] = include_bytes!("../fixtures/corrupt.acaciadata");

#[test]
fn opens_without_reformatting_source() {
    for fixture in [MINIMAL, RICH, UNKNOWN] {
        let source = GraphSourceDocument::parse(fixture).expect("fixture parses");
        assert_eq!(source.source_bytes(), fixture);
    }
}

#[test]
fn rich_source_builds_stable_element_index() {
    let source = GraphSourceDocument::parse(RICH).unwrap();
    assert_eq!(source.index().nodes.len(), 2);
    assert_eq!(source.index().ports.len(), 3);
    assert_eq!(source.index().edges.len(), 1);
    assert_eq!(source.index().variables.len(), 1);
    assert_eq!(source.index().groups.len(), 1);
    assert_eq!(source.index().notes.len(), 1);
    assert!(source.index().nodes.values().all(|span| span.0.start < span.0.end));
    let primary_port = "33333333-3333-4333-8333-333333333333"
        .parse::<acacia_graph::PortId>()
        .unwrap();
    let span = &source.index().ports[&primary_port].0;
    assert!(source.source_text()[span.clone()].contains("[nodes.ports.extensions]"));
}

#[test]
fn canonical_writer_uses_string_descriptor_keys_and_reparses() {
    let parsed = GraphSourceDocument::parse(RICH).unwrap();
    let canonical = GraphSourceDocument::from_graph(parsed.graph().clone()).unwrap();
    assert_eq!(canonical.graph(), parsed.graph());
    assert!(canonical.source_text().contains("domain = \"acacia.test\""));
    assert!(!canonical.source_text().contains("[domain]"));
}

#[test]
fn unknown_payload_is_typed_and_raw_source_is_exact() {
    let source = GraphSourceDocument::parse(UNKNOWN).unwrap();
    assert_eq!(source.graph().domain.key.as_str(), "vendor.missing");
    assert_eq!(source.graph().nodes[0].kind.key.as_str(), "vendor.missing.node");
    assert!(source.graph().extensions.contains_key("future_header"));
    assert!(source.graph().nodes[0].extensions.contains_key("vendor_blob"));
    assert_eq!(source.source_bytes(), UNKNOWN);

    let canonical = source.canonical_bytes().unwrap();
    let reparsed = GraphSourceDocument::parse(&canonical).unwrap();
    assert_eq!(reparsed.graph(), source.graph());
}

#[test]
fn corrupt_uuid_is_rejected() {
    assert!(matches!(
        GraphSourceDocument::parse(CORRUPT),
        Err(GraphSourceError::Decode(_))
    ));
}

#[test]
fn envelope_type_and_schema_are_strict() {
    let wrong_type = String::from_utf8(MINIMAL.to_vec())
        .unwrap()
        .replace("type = \"Graph\"", "type = \"Material\"");
    assert!(matches!(
        GraphSourceDocument::parse_str(&wrong_type),
        Err(GraphSourceError::WrongType { .. })
    ));

    let wrong_schema = String::from_utf8(MINIMAL.to_vec())
        .unwrap()
        .replace(GRAPH_SCHEMA, &format!("acacia.graph.v{}", u32::MAX));
    assert!(matches!(
        GraphSourceDocument::parse_str(&wrong_schema),
        Err(GraphSourceError::WrongSchema { .. })
    ));
}

#[test]
fn model_header_is_exposed_without_runtime_identity() {
    let source = GraphSourceDocument::parse(MINIMAL).unwrap();
    assert_eq!(source.graph().format_version, GRAPH_FORMAT_VERSION);
    assert_eq!(
        source.graph().id,
        "11111111-1111-4111-8111-111111111111".parse::<GraphId>().unwrap()
    );
    assert_eq!(source.graph().domain.id, source.graph().domain.key.descriptor_id());
}

#[test]
fn dotted_extension_table_without_header_parses() {
    let text = format!("{}\nextensions.custom = 1\n", std::str::from_utf8(MINIMAL).unwrap());
    let parsed = GraphSourceDocument::parse_str(&text).unwrap();
    assert!(parsed.graph().extensions.contains_key("custom"));
    assert_eq!(parsed.index().extensions, None);
}
