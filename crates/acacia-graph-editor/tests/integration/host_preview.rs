use std::sync::Arc;

use acacia_editor::host::EditorHost;
use acacia_editor::session::{AssetCreation, EditorSession};
use acacia_editor::state::ConsoleLevel;
use acacia_editor_host::editor_services::{EditorServiceInputs, EditorServices};
use acacia_editor_host::managed_editor::fixture::{build_fixture_assembly, managed_editor_dir};
use acacia_editor_host::managed_editor::{
    CoreClrDeclarationProducer, DeclarationProducer, ExtensionProvider, LoadedEditorDeclarations,
};
use acacia_editor_protocol::EditorHostRequest;
use acacia_graph::{GraphElementId, GraphNodePreviewAnswer, GraphNodePreviewPayload};
use acacia_graph_editor::routes::api;
use acacia_graph_editor::session::GraphEditing;

#[test]
fn managed_preview_exception_returns_failed_and_logs_stack_once_per_failure_transition() {
    let _turn = crate::managed_editor_turn();
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("preview-project");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();

    let marker_path = temp.path().join("preview-mode.txt");
    std::fs::write(&marker_path, "fail").unwrap();
    let escaped_marker = marker_path.to_string_lossy().replace('"', "\"\"");

    let source = format!(
        r#"
using System;
using System.IO;
using Acacia.Editor.Graphs;
using Acacia.Engine;

[GraphSchema("test.editor.authored")]
public sealed class PreviewFixtureSchemaProvider : GraphSchemaProvider
{{
    public override GraphSchema Schema() =>
        new()
        {{
            Domain = "test.editor.authored",
            Version = 0,
            Nodes =
            [
                new NodeKindDescriptor
                {{
                    Reference = "test.editor.authored.node.previewed",
                    Version = 0,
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
            Templates =
            [
                new GraphTemplate
                {{
                    Reference = "test.editor.authored.template.preview",
                    DisplayName = "Preview Graph",
                    Document = new GraphDocument(GraphId.New(), "test.editor.authored", 0),
                }},
            ],
        }};
}}

[GraphNodePreviewProvider("test.editor.authored")]
public sealed class FailingPreviewProvider : GraphNodePreviewProvider
{{
    private const string MarkerPath = @"{escaped_marker}";

    public override string GraphDomain => "test.editor.authored";

    public override GraphNodePreviewAnswer Preview(GraphNodePreviewRequest request)
    {{
        if (File.ReadAllText(MarkerPath).Trim() == "fail")
        {{
            ComputeBrokenPreview();
        }}

        return new GraphNodePreviewAnswer
        {{
            Node = request.Node,
            Payload = new GraphNodePreviewPayload.Summary("OK", "ready"),
        }};
    }}

    private static void ComputeBrokenPreview() =>
        throw new InvalidOperationException("preview shader failed");
}}
"#
    );

    let assembly = build_fixture_assembly(&managed_editor_dir(), temp.path(), &[("PreviewFixture.cs", &source)]);
    let (_, logs) = acacia_console::LogCollector::channel();
    let services = std::rc::Rc::new(
        EditorServices::new(EditorServiceInputs {
            session: std::rc::Rc::new(std::cell::RefCell::new(session)),
            managed_editor: Default::default(),
            dock: acacia_editor::dock::controller::DockState::new(),
            world_views: None,
            logs,
        })
        .unwrap(),
    );

    {
        let _host = services.extension_scope();
        let document = CoreClrDeclarationProducer
            .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
            .unwrap();
        services
            .install_extensions(LoadedEditorDeclarations::from_provider(
                document,
                ExtensionProvider::CoreClr,
            ))
            .unwrap();

        let host = EditorHost::new();
        let mut session = services.session().borrow_mut();
        let created = session.create_and_select_asset(AssetCreation::Template {
            kind: "graph",
            template: "test.editor.authored.template.preview",
        });
        assert!(created.is_success(), "{}", created.message);
        let (made, outcome) = session
            .graphs_mut()
            .create_graph_node("test.editor.authored.node.previewed", 0.0, 0.0);
        assert!(made.is_success(), "{}", made.message);
        let node_id = outcome
            .unwrap()
            .created
            .into_iter()
            .find_map(|el| match el {
                GraphElementId::Node(id) => Some(id),
                _ => None,
            })
            .unwrap();

        let query_previews = |session: &mut EditorSession| -> Vec<GraphNodePreviewAnswer> {
            let reply = host.dispatch(session, EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_NODE_PREVIEWS));
            assert!(reply.is_success(), "{reply:?}");
            let json = serde_json::to_value(reply.value.unwrap()).unwrap();
            serde_json::from_value(json).unwrap()
        };
        let preview_errors = |session: &EditorSession| -> Vec<String> {
            session
                .snapshot()
                .console_entries
                .iter()
                .filter(|entry| entry.level == ConsoleLevel::Error && entry.message.contains("preview shader failed"))
                .map(|entry| entry.message.clone())
                .collect()
        };

        // First failing query returns Failed and logs the full exception + stack trace once.
        let first = query_previews(&mut session);
        assert_eq!(
            first,
            vec![GraphNodePreviewAnswer {
                node: node_id,
                payload: GraphNodePreviewPayload::Failed {
                    message: "preview shader failed".to_string(),
                },
            }]
        );
        let errors = preview_errors(&session);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(
            errors[0].contains("InvalidOperationException") && errors[0].contains("ComputeBrokenPreview"),
            "Console entry must keep full exception type and stack trace: {}",
            errors[0]
        );

        // Repeated queries while still failing do not log again.
        let second = query_previews(&mut session);
        assert_eq!(second, first);
        assert_eq!(preview_errors(&session).len(), 1);

        // Recovery clears failing state without adding Console errors.
        std::fs::write(&marker_path, "ok").unwrap();
        let recovered = query_previews(&mut session);
        assert_eq!(
            recovered,
            vec![GraphNodePreviewAnswer {
                node: node_id,
                payload: GraphNodePreviewPayload::Summary {
                    text: "OK".to_string(),
                    detail: "ready".to_string(),
                },
            }]
        );
        assert_eq!(preview_errors(&session).len(), 1);

        // Failing again after recovery logs once more, and a repeat does not spam.
        std::fs::write(&marker_path, "fail").unwrap();
        let refailed = query_previews(&mut session);
        assert_eq!(refailed, first);
        assert_eq!(preview_errors(&session).len(), 2);

        let refailed_again = query_previews(&mut session);
        assert_eq!(refailed_again, first);
        assert_eq!(preview_errors(&session).len(), 2);
    }

    services.shutdown_with_host();
}

#[test]
fn in_process_failed_preview_logs_once_per_failure_transition_and_resets_on_provider_clear() {
    use acacia_graph::{
        DynamicPortPolicy, GraphCapabilities, GraphDocument, GraphId, GraphNodePreviewMode, GraphNodePreviewProvider,
        GraphNodePreviewRequest, GraphNodePreviewSpec, GraphSchema, GraphSourceDocument, NodeCapabilities,
        NodeKindDescriptor, descriptor,
    };
    use std::sync::atomic::{AtomicBool, Ordering};

    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("rust-preview-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();

    let node_kind = NodeKindDescriptor {
        reference: descriptor("test.editor.authored.node.previewed").unwrap(),
        version: 0,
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
    let mut doc = GraphDocument::new(GraphId::new(), descriptor("test.editor.authored").unwrap(), 0);
    doc.nodes.push(node);

    let schema = GraphSchema {
        domain: descriptor("test.editor.authored").unwrap(),
        version: 0,
        capabilities: GraphCapabilities::empty(),
        types: Vec::new(),
        edges: Vec::new(),
        nodes: vec![node_kind],
        templates: Vec::new(),
        settings: Vec::new(),
        variable_types: Vec::new(),
        point_surfaces: Vec::new(),
        node_previews: vec![GraphNodePreviewSpec {
            node_kind: descriptor("test.editor.authored.node.previewed").unwrap(),
            mode: GraphNodePreviewMode::Summary,
        }],
        subgraphs: Vec::new(),
    };
    assert!(
        session
            .graphs_mut()
            .replace_graph_schemas(vec![schema], None)
            .is_success()
    );

    let graph_path = project_dir.join("assets/graphs/preview.acaciadata");
    std::fs::create_dir_all(graph_path.parent().unwrap()).unwrap();
    let source = GraphSourceDocument::from_graph(doc).unwrap();
    std::fs::write(&graph_path, source.source_bytes()).unwrap();
    assert!(session.refresh_assets().is_success());
    let asset_id = session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/graphs/preview.acaciadata")
        .unwrap()
        .id
        .clone();
    assert!(session.select_asset(&asset_id).is_success());

    struct ToggleProvider {
        failing: Arc<AtomicBool>,
    }

    impl GraphNodePreviewProvider for ToggleProvider {
        fn graph_domain(&self) -> &str {
            "test.editor.authored"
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

    let failing = Arc::new(AtomicBool::new(true));
    session
        .graphs_mut()
        .register_node_preview_provider(Arc::new(ToggleProvider {
            failing: Arc::clone(&failing),
        }));

    let host = EditorHost::new();
    let count_errors = |session: &EditorSession| -> usize {
        session
            .snapshot()
            .console_entries
            .into_iter()
            .filter(|entry| entry.level == ConsoleLevel::Error && entry.message.contains("bad noise input"))
            .count()
    };

    let first = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_NODE_PREVIEWS),
    );
    assert!(first.is_success(), "{first:?}");
    let first_json = serde_json::to_value(first.value.unwrap()).unwrap();
    let answers: Vec<GraphNodePreviewAnswer> = serde_json::from_value(first_json).unwrap();
    assert_eq!(
        answers,
        vec![GraphNodePreviewAnswer {
            node: node_id,
            payload: GraphNodePreviewPayload::Failed {
                message: "bad noise input".to_string(),
            },
        }]
    );
    assert_eq!(count_errors(&session), 1);

    let second = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_NODE_PREVIEWS),
    );
    assert!(second.is_success(), "{second:?}");
    assert_eq!(count_errors(&session), 1);

    // Clearing and reinstalling providers (reload) reports a continuing failure once again.
    session.graphs_mut().clear_node_preview_providers();
    session
        .graphs_mut()
        .register_node_preview_provider(Arc::new(ToggleProvider {
            failing: Arc::clone(&failing),
        }));
    let third = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_NODE_PREVIEWS),
    );
    assert!(third.is_success(), "{third:?}");
    assert_eq!(count_errors(&session), 2);
}

#[test]
fn install_graph_extensions_reports_unreadable_project_packages_once_without_compiler_refusal() {
    let _turn = crate::managed_editor_turn();
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("broken-project");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();

    let manifest_path = project_dir.join("broken-project.acaprj");
    assert!(
        manifest_path.exists(),
        "expected manifest at {}",
        manifest_path.display()
    );
    std::fs::write(&manifest_path, "not valid toml = [").unwrap();

    let source = r#"
using Acacia.Editor.Graphs;
using Acacia.Engine;

[GraphSchema("test.editor.authored")]
public sealed class UnreadableProjectSchemaProvider : GraphSchemaProvider
{
    public override GraphSchema Schema() =>
        new()
        {
            Domain = "test.editor.authored",
            Version = 0,
            Templates =
            [
                new GraphTemplate
                {
                    Reference = "test.editor.authored.template.broken",
                    DisplayName = "Broken Project Blank",
                    Document = new GraphDocument(GraphId.New(), "test.editor.authored", 0),
                },
            ],
        };
}

[GraphLiveAdapter("test.editor.authored")]
public sealed class UnreadableProjectLiveAdapter : GraphLiveAdapter
{
    public override string GraphDomain => "test.editor.authored";
    public override string InspectionDomain => "test.editor.authored.live";
    public override GraphLiveReading MapSnapshot(GraphLiveContext context, GraphLiveSnapshot snapshot) => new();
}

[GraphNodePreviewProvider("test.editor.authored")]
public sealed class UnreadableProjectPreviewProvider : GraphNodePreviewProvider
{
    public override string GraphDomain => "test.editor.authored";
    public override GraphNodePreviewAnswer Preview(GraphNodePreviewRequest request) =>
        new() { Node = request.Node, Payload = new GraphNodePreviewPayload.Pending() };
}
"#;
    let assembly = build_fixture_assembly(&managed_editor_dir(), temp.path(), &[("BrokenProject.cs", source)]);
    let (_, logs) = acacia_console::LogCollector::channel();
    let services = std::rc::Rc::new(
        EditorServices::new(EditorServiceInputs {
            session: std::rc::Rc::new(std::cell::RefCell::new(session)),
            managed_editor: Default::default(),
            dock: acacia_editor::dock::controller::DockState::new(),
            world_views: None,
            logs,
        })
        .unwrap(),
    );

    {
        let _host = services.extension_scope();
        let document = CoreClrDeclarationProducer
            .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
            .unwrap();
        services
            .install_extensions(LoadedEditorDeclarations::from_provider(
                document,
                ExtensionProvider::CoreClr,
            ))
            .unwrap();
    }

    let session = services.session().borrow();
    assert!(session.graphs().graph_templates().is_empty());
    assert_ne!(
        session
            .graphs()
            .live_adapter_for_domain("test.editor.authored")
            .map(|adapter| adapter.inspection_domain().to_owned())
            .as_deref(),
        Some("test.editor.authored.live"),
        "dynamic live adapter must not be installed when project packages cannot be read"
    );
    assert!(!session.graphs().has_node_preview_provider("test.editor.authored"));

    let console: Vec<String> = session
        .snapshot()
        .console_entries
        .iter()
        .map(|entry| entry.message.clone())
        .collect();
    let manifest_errors: Vec<&String> = console
        .iter()
        .filter(|message| message.contains("broken-project.acaprj"))
        .collect();
    assert_eq!(
        manifest_errors.len(),
        1,
        "expected exactly one package-read error naming the project file: {console:?}"
    );
    assert!(
        !console
            .iter()
            .any(|message| message.to_ascii_lowercase().contains("no graph compiler")),
        "must not report missing-compiler errors when project packages could not be read: {console:?}"
    );
    drop(session);
    services.shutdown_with_host();
}
