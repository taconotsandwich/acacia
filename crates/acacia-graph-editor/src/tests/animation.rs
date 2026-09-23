use acacia_editor_rs::EditorPluginSession;
use acacia_graph::GraphSchema;
use acacia_script_rs::editor::{EDITOR_DECLARATIONS, EditorDeclarationKind, EditorGraphSchema};

#[test]
fn the_package_editor_declares_the_animation_graph_domain() {
    assert!(EDITOR_DECLARATIONS.iter().any(|entry| {
        entry.plugin == "acacia_graph_editor"
            && entry.kind
                == EditorDeclarationKind::GraphSchema(EditorGraphSchema {
                    domain: "acacia.animation3d",
                })
    }));
    let session = EditorPluginSession::new(|_, _| Err("no host".into()));

    let reply = session
        .call("graphSchemas", &serde_json::Value::Null)
        .unwrap();

    assert_eq!(reply["failures"], serde_json::json!([]));
    let schemas: Vec<GraphSchema> = serde_json::from_value(reply["schemas"].clone()).unwrap();
    assert!(schemas.iter().any(
        |schema| schema.domain.key.as_str() == "acacia.animation3d" && !schema.nodes.is_empty()
    ));
}
