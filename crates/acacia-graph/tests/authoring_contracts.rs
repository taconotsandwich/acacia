use acacia_graph::{
    GraphElementId, GraphFragment, GraphMigration, GraphMigrationError, GraphMigrationResult,
    GraphMigrationScope, GraphSourceDocument, GRAPH_CLIPBOARD_MIME,
};

const RICH: &[u8] = include_bytes!("fixtures/rich.acaciadata");

#[test]
fn clipboard_fragment_is_versioned_toml_with_domain_identity() {
    assert_eq!(GRAPH_CLIPBOARD_MIME, "application/x-acacia-graph+toml");
    let graph = GraphSourceDocument::parse(RICH).unwrap().into_graph();
    let mut fragment = GraphFragment::new(graph.domain.clone());
    fragment.nodes = graph.nodes;
    fragment.edges = graph.edges;
    fragment.variables = graph.variables;
    fragment.groups = graph.groups;
    fragment.notes = graph.notes;
    fragment.extensions.insert(
        "vendor".to_string(),
        toml::Value::String("kept".to_string()),
    );

    let encoded = fragment.to_toml().unwrap();
    assert!(encoded.contains("domain = \"acacia.test\""));
    let decoded = GraphFragment::from_toml(&encoded).unwrap();
    assert_eq!(decoded, fragment);
}

#[test]
fn from_selection_captures_named_elements_and_both_endpoint_edges() {
    let graph = GraphSourceDocument::parse(RICH).unwrap().into_graph();
    let node_a = graph.nodes[0].id;
    let node_b = graph.nodes[1].id;
    let variable = graph.variables[0].id;
    let group = graph.groups[0].id;
    let note = graph.notes[0].id;

    // Selecting only one endpoint of the wire drops the dangling edge but keeps
    // the node (with its embedded ports) and every other named element.
    let partial = GraphFragment::from_selection(
        &graph,
        [
            GraphElementId::Node(node_a),
            GraphElementId::Variable(variable),
            GraphElementId::Group(group),
            GraphElementId::Note(note),
        ],
    );
    assert_eq!(partial.domain, graph.domain);
    assert_eq!(partial.nodes.len(), 1);
    assert_eq!(partial.nodes[0].id, node_a);
    assert!(
        !partial.nodes[0].ports.is_empty(),
        "ports travel embedded in their owning node"
    );
    assert!(
        partial.edges.is_empty(),
        "an edge with one unselected endpoint is dropped"
    );
    assert_eq!(partial.variables.len(), 1);
    assert_eq!(partial.groups.len(), 1);
    assert_eq!(partial.notes.len(), 1);

    // Selecting BOTH endpoints keeps the connecting wire between them.
    let full = GraphFragment::from_selection(
        &graph,
        [GraphElementId::Node(node_a), GraphElementId::Node(node_b)],
    );
    assert_eq!(full.nodes.len(), 2);
    assert_eq!(full.edges.len(), 1);
    assert_eq!(full.edges[0].id, graph.edges[0].id);

    // A bare port or edge named in the selection pulls in nothing on its own:
    // ports ride with nodes, edges are derived from the selected node set.
    let port = graph.nodes[0].ports[0].id;
    let edge = graph.edges[0].id;
    let noise = GraphFragment::from_selection(
        &graph,
        [GraphElementId::Port(port), GraphElementId::Edge(edge)],
    );
    assert!(noise.nodes.is_empty());
    assert!(noise.edges.is_empty());
    assert!(noise.variables.is_empty());
    assert!(noise.groups.is_empty());
    assert!(noise.notes.is_empty());
}

struct BumpDomainVersion;

impl GraphMigration for BumpDomainVersion {
    fn scope(&self) -> GraphMigrationScope {
        GraphMigrationScope::Domain(acacia_graph::descriptor("acacia.test").unwrap())
    }

    fn source_version(&self) -> u32 {
        1
    }

    fn target_version(&self) -> u32 {
        2
    }

    fn migrate(
        &self,
        graph: &acacia_graph::GraphDocument,
    ) -> Result<GraphMigrationResult, GraphMigrationError> {
        if graph.domain_version != self.source_version() {
            return Err(GraphMigrationError::VersionMismatch {
                expected: self.source_version(),
                actual: graph.domain_version,
            });
        }
        let mut document = graph.clone();
        document.domain_version = self.target_version();
        Ok(GraphMigrationResult {
            document,
            notes: vec!["domain version advanced".to_string()],
        })
    }
}

#[test]
fn migration_is_pure_and_does_not_change_source_bytes() {
    let source = GraphSourceDocument::parse(RICH).unwrap();
    let before = source.source_bytes().to_vec();
    let migrated = BumpDomainVersion.migrate(source.graph()).unwrap();
    assert_eq!(migrated.document.domain_version, 2);
    assert_eq!(source.graph().domain_version, 1);
    assert_eq!(source.source_bytes(), before);
}
