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
        capabilities: NodeCapabilities::SELECTABLE | NodeCapabilities::MOVABLE,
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

    // Panning alone does not re-evaluate previews, so the cached failure stays visible.
    failing.store(false, Ordering::Relaxed);
    thread
        .handle()
        .command(|session| session.graphs_mut().set_graph_viewport([-180.0, -200.0], 1.0))
        .unwrap();
    run_until_idle(&mut app);
    {
        let store = app.world.resource::<UIDocumentStore>();
        let doc = store.get(entity).unwrap();
        assert!(!acacia_ui_mount::presentation_hidden(&app.world, doc, label).unwrap());
    }

    // Recovering via an authored edit hides the preview error label and clears preview-failed.
    let moved = thread
        .handle()
        .command(move |session| session.graphs_mut().move_graph_node(&node_id.to_string(), 40.0, 0.0).0)
        .unwrap();
    assert!(moved.is_success(), "{}", moved.message);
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

    // Failing again on a subsequent edit shows the error and logs once more.
    failing.store(true, Ordering::Relaxed);
    let moved_again = thread
        .handle()
        .command(move |session| session.graphs_mut().move_graph_node(&node_id.to_string(), 80.0, 0.0).0)
        .unwrap();
    assert!(moved_again.is_success(), "{}", moved_again.message);
    run_until_idle(&mut app);
    {
        let store = app.world.resource::<UIDocumentStore>();
        let doc = store.get(entity).unwrap();
        assert!(!acacia_ui_mount::presentation_hidden(&app.world, doc, label).unwrap());
    }
    assert_eq!(error_count(&thread), 2);

    // Replacing the preview provider (code reload) also re-evaluates and clears the failure.
    let healthy = Arc::new(TogglePreviewProvider {
        failing: Arc::new(AtomicBool::new(false)),
    });
    thread
        .handle()
        .with_session(move |session| {
            session.graphs_mut().register_node_preview_provider(healthy);
            session.publish_snapshot();
        })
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

    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn graph_panel_evaluates_node_previews_only_on_initial_show_edit_and_provider_reload() {
    use std::sync::atomic::AtomicUsize;

    struct CountingProvider {
        calls: Arc<AtomicUsize>,
        failing: Arc<AtomicBool>,
    }

    impl GraphNodePreviewProvider for CountingProvider {
        fn graph_domain(&self) -> &str {
            DOMAIN
        }

        fn preview(&self, request: &GraphNodePreviewRequest) -> GraphNodePreviewAnswer {
            self.calls.fetch_add(1, Ordering::Relaxed);
            let payload = if self.failing.load(Ordering::Relaxed) {
                GraphNodePreviewPayload::Failed {
                    message: "counting failure".to_string(),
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
        capabilities: NodeCapabilities::SELECTABLE | NodeCapabilities::MOVABLE,
        dynamic_ports: DynamicPortPolicy::None,
        semantic_parents: Vec::new(),
        view_key: None,
        instance_kind: None,
        ordered_children: false,
    };
    let node_a = node_kind.instantiate([0.0, 0.0], None).unwrap();
    let node_b = node_kind.instantiate([260.0, 0.0], None).unwrap();
    let (id_a, id_b) = (node_a.id, node_b.id);
    let mut document = GraphDocument::new(GraphId::new(), descriptor(DOMAIN).unwrap(), 1);
    document.nodes = vec![node_a, node_b];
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
    let calls = Arc::new(AtomicUsize::new(0));
    let provider = Arc::new(CountingProvider {
        calls: Arc::clone(&calls),
        failing: Arc::new(AtomicBool::new(true)),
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

    // Initial show evaluates once per previewed node (2 nodes).
    assert_eq!(calls.load(Ordering::Relaxed), 2);
    let key_a = format!("node:{id_a}");
    let label_a = item(&app, entity, "graph-items", &key_a, "graph-node-preview-error");
    {
        let store = app.world.resource::<UIDocumentStore>();
        let doc = store.get(entity).unwrap();
        assert!(!acacia_ui_mount::presentation_hidden(&app.world, doc, label_a).unwrap());
    }

    // Pan, zoom, selection, node drag preview, and live-state update add zero calls.
    thread
        .handle()
        .command(|session| session.graphs_mut().set_graph_viewport([-120.0, -140.0], 1.0))
        .unwrap();
    run_until_idle(&mut app);
    thread
        .handle()
        .command(|session| session.graphs_mut().set_graph_viewport([-120.0, -140.0], 1.5))
        .unwrap();
    run_until_idle(&mut app);
    thread
        .handle()
        .command(move |session| {
            session
                .graphs_mut()
                .select_graph_element_by_id("node", &id_a.to_string(), false)
        })
        .unwrap();
    run_until_idle(&mut app);
    let snapshot = thread
        .handle()
        .with_session(|session| session.graphs().graph_snapshot().unwrap())
        .unwrap();
    let drag_preview = acacia_graph_editor::frame::GraphNodePreview {
        asset: snapshot.asset_id,
        revision: snapshot.revision,
        node: id_a.to_string(),
        position: [32.0, 24.0],
    };
    let _ = thread
        .handle()
        .graph_frame(None, Some(drag_preview), None, false, false)
        .unwrap();
    let _ = thread.handle().graph_frame(None, None, None, true, false).unwrap();
    assert_eq!(
        calls.load(Ordering::Relaxed),
        2,
        "pan, zoom, selection, drag preview, and live update must not re-evaluate previews"
    );

    // During a drag that changes the revision each frame, defer evaluation until drag end.
    for x in [280.0, 290.0] {
        let moved = thread
            .handle()
            .command(move |session| session.graphs_mut().move_graph_node(&id_b.to_string(), x, 10.0).0)
            .unwrap();
        assert!(moved.is_success(), "{}", moved.message);
        let _ = thread.handle().graph_frame(None, None, None, false, true).unwrap();
    }
    assert_eq!(
        calls.load(Ordering::Relaxed),
        2,
        "deferred frames during a revision-changing drag must not evaluate previews"
    );
    let _ = thread.handle().graph_frame(None, None, None, false, false).unwrap();
    assert_eq!(
        calls.load(Ordering::Relaxed),
        4,
        "ending a revision-changing drag must evaluate once per previewed node"
    );

    // An authored edit adds one evaluation per previewed node (4 -> 6).
    let moved = thread
        .handle()
        .command(move |session| session.graphs_mut().move_graph_node(&id_b.to_string(), 300.0, 20.0).0)
        .unwrap();
    assert!(moved.is_success(), "{}", moved.message);
    run_until_idle(&mut app);
    assert_eq!(
        calls.load(Ordering::Relaxed),
        6,
        "an edit must evaluate once per previewed node"
    );

    // Replacing the provider evaluates once per previewed node (6 -> 8) and clears the error.
    let healthy_failing = Arc::new(AtomicBool::new(false));
    let healthy = Arc::new(CountingProvider {
        calls: Arc::clone(&calls),
        failing: Arc::clone(&healthy_failing),
    });
    thread
        .handle()
        .with_session(move |session| {
            session.graphs_mut().register_node_preview_provider(healthy);
            session.publish_snapshot();
        })
        .unwrap();
    run_until_idle(&mut app);
    assert_eq!(
        calls.load(Ordering::Relaxed),
        8,
        "replacing the preview provider must evaluate once per previewed node"
    );
    {
        let store = app.world.resource::<UIDocumentStore>();
        let doc = store.get(entity).unwrap();
        assert!(
            acacia_ui_mount::presentation_hidden(&app.world, doc, label_a).unwrap(),
            "replacing with a healthy provider must clear the failure shown on the node"
        );
    }

    // A route evaluation updates the shared failure map and the panel displays it without re-evaluating.
    healthy_failing.store(true, Ordering::Relaxed);
    let reply = thread.handle().dispatch(acacia_editor_protocol::EditorHostRequest::new(
        acacia_graph_editor::routes::api::EDITOR_SESSION_GRAPH_NODE_PREVIEWS,
    ));
    assert!(reply.is_success(), "{reply:?}");
    run_until_idle(&mut app);
    assert_eq!(
        calls.load(Ordering::Relaxed),
        10,
        "route evaluation must update the panel from the shared map without triggering panel re-evaluation"
    );
    {
        let store = app.world.resource::<UIDocumentStore>();
        let doc = store.get(entity).unwrap();
        assert!(!acacia_ui_mount::presentation_hidden(&app.world, doc, label_a).unwrap());
    }

    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn managed_preview_provider_reads_open_graph_and_selection_through_panel_and_route() {
    use acacia_editor_host::managed_editor::fixture::{build_fixture_assembly, managed_editor_dir};
    use acacia_editor_host::managed_editor::{
        CoreClrDeclarationProducer, DeclarationProducer, ExtensionProvider, LoadedEditorDeclarations,
    };
    use acacia_editor_protocol::EditorHostRequest;
    use acacia_graph_editor::routes::api;

    let _turn = crate::managed_editor_turn();
    let marker_temp = tempfile::tempdir().unwrap();
    let marker_path = marker_temp.path().join("reentrant-preview.log");
    let escaped_marker = marker_path.to_string_lossy().replace('"', "\"\"");

    let source = format!(
        r#"
using System;
using System.IO;
using Acacia.Editor.Graphs;
using Acacia.Editor.World;
using Acacia.Engine;

[GraphSchema("test.editor.authored")]
public sealed class ReentrantPreviewSchemaProvider : GraphSchemaProvider
{{
    public override GraphSchema Schema() =>
        new()
        {{
            Domain = "test.editor.authored",
            Version = 1,
            Nodes =
            [
                new NodeKindDescriptor
                {{
                    Reference = "test.editor.authored.node.previewed",
                    Version = 1,
                    Title = "Previewed",
                    Category = "Test",
                    Capabilities = NodeCapabilities.Selectable,
                }},
            ],
            NodePreviews =
            [
                new GraphNodePreviewSpec
                {{
                    NodeKind = "test.editor.authored.node.previewed",
                    Mode = GraphNodePreviewMode.Summary,
                }},
            ],
        }};
}}

[GraphNodePreviewProvider("test.editor.authored")]
public sealed class ReentrantPreviewProvider : GraphNodePreviewProvider
{{
    private const string MarkerPath = @"{escaped_marker}";

    public override string GraphDomain => "test.editor.authored";

    public override GraphNodePreviewAnswer Preview(GraphNodePreviewRequest request)
    {{
        var session = GraphEditor.ActiveSession()
            ?? throw new InvalidOperationException("No active graph session.");
        var snapshot = session.Snapshot();
        var selected = Selection.Nodes;
        var summary = $"nodes:{{snapshot.Document.Nodes.Count}};sel:{{selected.Count}}";
        File.AppendAllText(MarkerPath, summary + "\n");
        return new GraphNodePreviewAnswer
        {{
            Node = request.Node,
            Payload = new GraphNodePreviewPayload.Summary(summary, "ok"),
        }};
    }}
}}
"#
    );
    let assembly = build_fixture_assembly(
        &managed_editor_dir(),
        marker_temp.path(),
        &[("ReentrantPreview.cs", &source)],
    );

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
        capabilities: NodeCapabilities::SELECTABLE | NodeCapabilities::MOVABLE,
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

    let (_temp, mut app, thread, entity, _source) = project_fixture_source(&bytes);
    let created_world_node = thread
        .handle()
        .command(|session| {
            session.new_world(Some("assets/worlds/preview.acacia".to_owned()));
            session.create_node()
        })
        .unwrap();
    assert!(created_world_node.is_success(), "{}", created_world_node.message);

    // Install CoreCLR extensions on the session thread and let the mounted panel evaluate once.
    thread
        .handle()
        .with_services(move |services| {
            let document = CoreClrDeclarationProducer
                .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
                .unwrap();
            services
                .install_extensions(LoadedEditorDeclarations::from_provider(
                    document,
                    ExtensionProvider::CoreClr,
                ))
                .unwrap();
            services.session().borrow_mut().publish_snapshot();
        })
        .unwrap();
    run_until_idle(&mut app);

    let panel_log = std::fs::read_to_string(&marker_path).unwrap_or_default();
    assert!(
        panel_log.lines().any(|line| line == "nodes:1;sel:1"),
        "panel preview evaluation must let C# read open graph and selection: log={panel_log:?}, console={:?}",
        thread.handle().read().snapshot.console_entries
    );
    let key = format!("node:{node_id}");
    let label = item(&app, entity, "graph-items", &key, "graph-node-preview-error");
    {
        let store = app.world.resource::<UIDocumentStore>();
        let doc = store.get(entity).unwrap();
        assert!(acacia_ui_mount::presentation_hidden(&app.world, doc, label).unwrap());
    }

    // Now invoke the live route path as well.
    let reply = thread
        .handle()
        .dispatch(EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_NODE_PREVIEWS));
    assert!(reply.is_success(), "{reply:?}");
    let json = serde_json::to_value(reply.value.unwrap()).unwrap();
    let answers: Vec<GraphNodePreviewAnswer> = serde_json::from_value(json).unwrap();
    assert_eq!(
        answers,
        vec![GraphNodePreviewAnswer {
            node: node_id,
            payload: GraphNodePreviewPayload::Summary {
                text: "nodes:1;sel:1".to_string(),
                detail: "ok".to_string(),
            },
        }]
    );
    let errors: Vec<String> = thread
        .handle()
        .read()
        .snapshot
        .console_entries
        .iter()
        .filter(|entry| entry.level == ConsoleLevel::Error)
        .map(|entry| entry.message.clone())
        .collect();
    assert!(errors.is_empty(), "unexpected Console errors: {errors:?}");

    app.shutdown().unwrap();
    thread.stop().unwrap();
}
