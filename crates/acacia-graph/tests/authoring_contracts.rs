use acacia_graph::{
    GraphFragment, GraphMigration, GraphMigrationError, GraphMigrationResult, GraphMigrationScope,
    GraphSourceDocument, GRAPH_CLIPBOARD_MIME,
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
