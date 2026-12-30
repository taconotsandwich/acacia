use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use acacia_editor::state::ConsoleLevel;
use acacia_graph::{
    DynamicPortPolicy, GraphCapabilities, GraphDocument, GraphId, GraphNodePreviewAnswer, GraphNodePreviewMode,
    GraphNodePreviewPayload, GraphNodePreviewProvider, GraphNodePreviewRequest, GraphNodePreviewSpec, GraphSchema,
    GraphSourceDocument, NodeCapabilities, NodeKindDescriptor, descriptor,
};
use acacia_graph_editor::session::GraphEditing;

use super::*;

const DOMAIN: &str = "test.editor.authored";
const PREVIEWED: &str = "test.editor.authored.node.previewed";

struct TogglePreviewProvider {
    failing: Arc<AtomicBool>,
}

impl GraphNodePreviewProvider for TogglePreviewProvider {
    fn graph_domain(&self) -> &str {
        DOMAIN
    }

    fn preview(&self, request: &GraphNodePreviewRequest) -> GraphNodePreviewAnswer {
        let payload = if self.failing.load(Ordering::Relaxed) {
            GraphNodePreviewPayload::Failed {
                message: "bad noise input".to_string(),
            }
        } else {
            GraphNodePreviewPayload::Summary {
                text: "OK".to_string(),
                detail: "ready".to_string(),
            }
        };
        GraphNodePreviewAnswer {
            node: request.node,
            payload,
        }
    }
}

fn element_classes(app: &App, entity: acacia_core::Entity, element: acacia_core::Entity) -> Vec<String> {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let node = document.resolve(&app.world, element).unwrap();
    let views = acacia_ui_mount::UIWorldViews::new(&app.world);
    views.tree(document).classes(node).to_vec()
}

#[test]
fn graph_panel_shows_failed_node_preview_on_node_and_clears_on_recovery() {
    let node_kind = NodeKindDescriptor {
        reference: descriptor(PREVIEWED).unwrap(),
        version: 1,
        title: "Previewed".to_string(),
        category: "Test".to_string(),
        icon: None,
        search_terms: Vec::new(),
        documentation: None,
        ports: Vec::new(),
        properties: Vec::new(),
        capabilities: NodeCapabilities::SELECTABLE,
        dynamic_ports: DynamicPortPolicy::None,
        semantic_parents: Vec::new(),
        view_key: None,
        instance_kind: None,
        ordered_children: false,
    };
    let node = node_kind.instantiate([0.0, 0.0], None).unwrap();
    let node_id = node.id;
    let mut document = GraphDocument::new(GraphId::new(), descriptor(DOMAIN).unwrap(), 1);
    document.nodes.push(node);
    let bytes = GraphSourceDocument::from_graph(document)
        .unwrap()
        .source_bytes()
        .to_vec();

    let schema = GraphSchema {
        domain: descriptor(DOMAIN).unwrap(),
        version: 1,
        capabilities: GraphCapabilities::empty(),
        types: Vec::new(),
        edges: Vec::new(),
        nodes: vec![node_kind],
        templates: Vec::new(),
        settings: Vec::new(),
        variable_types: Vec::new(),
        point_surfaces: Vec::new(),
        node_previews: vec![GraphNodePreviewSpec {
            node_kind: descriptor(PREVIEWED).unwrap(),
            mode: GraphNodePreviewMode::Summary,
        }],
        subgraphs: Vec::new(),
    };

    let (_temp, mut app, thread, entity, _source) = project_fixture_source(&bytes);
    let failing = Arc::new(AtomicBool::new(true));
    let provider = Arc::new(TogglePreviewProvider {
        failing: Arc::clone(&failing),
    });
    let replaced = thread
        .handle()
        .command(move |session| {
            let result = session.graphs_mut().replace_graph_schemas(vec![schema], None);
            session.graphs_mut().register_node_preview_provider(provider);
            result
        })
        .unwrap();
    assert!(replaced.is_success(), "{}", replaced.message);
    run_until_idle(&mut app);

    let key = format!("node:{node_id}");
    let label = item(&app, entity, "graph-items", &key, "graph-node-preview-error");
    let wrapper = item(&app, entity, "graph-items", &key, "graph-item");
    {
        let store = app.world.resource::<UIDocumentStore>();
        let doc = store.get(entity).unwrap();
        assert!(!acacia_ui_mount::presentation_hidden(&app.world, doc, label).unwrap());
        assert_eq!(
            acacia_ui_mount::presentation_text(&app.world, doc, label).unwrap(),
            "bad noise input"
        );
    }
    assert!(
        element_classes(&app, entity, wrapper)
            .iter()
            .any(|class| class == "preview-failed")
    );

    let error_count = |thread: &SessionThread| -> usize {
        thread
            .handle()
            .read()
            .snapshot
            .console_entries
            .iter()
            .filter(|entry| entry.level == ConsoleLevel::Error && entry.message.contains("bad noise input"))
            .count()
    };
    assert_eq!(error_count(&thread), 1);

    // Another refresh while still failing does not duplicate the Console error.
    thread
        .handle()
        .command(|session| session.graphs_mut().set_graph_viewport([-190.0, -200.0], 1.0))
        .unwrap();
    run_until_idle(&mut app);
    assert_eq!(error_count(&thread), 1);

    // Recovering hides the preview error label and clears the preview-failed class.
    failing.store(false, Ordering::Relaxed);
    thread
        .handle()
        .command(|session| session.graphs_mut().set_graph_viewport([-180.0, -200.0], 1.0))
        .unwrap();
    run_until_idle(&mut app);
    {
        let store = app.world.resource::<UIDocumentStore>();
        let doc = store.get(entity).unwrap();
        assert!(acacia_ui_mount::presentation_hidden(&app.world, doc, label).unwrap());
    }
    assert!(
        !element_classes(&app, entity, wrapper)
            .iter()
            .any(|class| class == "preview-failed")
    );

    // Failing again shows the error and logs once more.
    failing.store(true, Ordering::Relaxed);
    thread
        .handle()
        .command(|session| session.graphs_mut().set_graph_viewport([-170.0, -200.0], 1.0))
        .unwrap();
    run_until_idle(&mut app);
    {
        let store = app.world.resource::<UIDocumentStore>();
        let doc = store.get(entity).unwrap();
        assert!(!acacia_ui_mount::presentation_hidden(&app.world, doc, label).unwrap());
    }
    assert_eq!(error_count(&thread), 2);

    app.shutdown().unwrap();
    thread.stop().unwrap();
}
