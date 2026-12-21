use super::*;
use crate::session::GraphEditing;
use acacia_editor::session::{AssetCreation, EditorSession};
use acacia_editor_host::session_thread::SessionThread;
use acacia_graph::{
    DynamicPortPolicy, GraphCapabilities, GraphDocument, GraphElementId, GraphId, GraphSchema, GraphTemplate,
    NodeCapabilities, NodeKindDescriptor, descriptor,
};

#[test]
fn double_click_enters_region_via_pointer_click_count() {
    const DOMAIN: &str = "test.editor.authored";
    const TEMPLATE: &str = "test.editor.authored.template.states";
    const MACHINE: &str = "test.editor.authored.node.machine";
    const STEP: &str = "test.editor.authored.node.step";

    let kind = |key: &str, title: &str, parents: &[&str]| NodeKindDescriptor {
        reference: descriptor(key).unwrap(),
        version: 1,
        title: title.to_owned(),
        category: "Regions".to_owned(),
        icon: None,
        search_terms: Vec::new(),
        documentation: None,
        ports: Vec::new(),
        properties: Vec::new(),
        capabilities: NodeCapabilities::SELECTABLE,
        dynamic_ports: DynamicPortPolicy::None,
        semantic_parents: parents.iter().map(|p| descriptor(p).unwrap()).collect(),
        view_key: None,
        instance_kind: None,
        ordered_children: false,
    };

    let schema = GraphSchema {
        settings: Vec::new(),
        variable_types: Vec::new(),
        point_surfaces: Vec::new(),
        node_previews: Vec::new(),
        subgraphs: Vec::new(),
        domain: descriptor(DOMAIN).unwrap(),
        version: 1,
        capabilities: GraphCapabilities::empty(),
        types: Vec::new(),
        edges: Vec::new(),
        nodes: vec![kind(MACHINE, "Machine", &[]), kind(STEP, "Step", &[MACHINE])],
        templates: vec![GraphTemplate {
            reference: descriptor(TEMPLATE).unwrap(),
            display_name: "Regions".to_owned(),
            document: GraphDocument::new(GraphId::new(), descriptor(DOMAIN).unwrap(), 1),
            name_setting: None,
        }],
    };

    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    session.graphs_mut().replace_graph_schemas(vec![schema], None);
    let created = session.create_and_select_asset(AssetCreation::Template {
        kind: "graph",
        template: TEMPLATE,
    });
    assert!(created.is_success(), "{}", created.message);
    let (node_res, outcome) = session.graphs_mut().create_graph_node(MACHINE, 0.0, 0.0);
    assert!(node_res.is_success(), "{}", node_res.message);
    let machine_id = outcome
        .unwrap()
        .created
        .into_iter()
        .find_map(|el| match el {
            GraphElementId::Node(id) => Some(id),
            _ => None,
        })
        .unwrap();

    let thread = SessionThread::spawn(move || session).unwrap();
    let handle = thread.handle();
    let mut graph = Graph::default();

    // Single click (click_count = 1) does NOT enter the container region.
    graph.node_clicked(machine_id.to_string(), 1, &handle).unwrap();
    let region_after_one = handle
        .with_session(|s| s.graphs().graph_snapshot().unwrap().view.region)
        .unwrap();
    assert!(region_after_one.is_empty());

    // Double click (click_count = 2 from multi-tap interaction) enters the region.
    graph.node_clicked(machine_id.to_string(), 2, &handle).unwrap();
    let region_after_two = handle
        .with_session(|s| s.graphs().graph_snapshot().unwrap().view.region)
        .unwrap();
    assert_eq!(region_after_two, vec![machine_id]);

    thread.stop().unwrap();
}

#[test]
fn grid_paths_places_horizontal_ticks_along_ascending_y() {
    let grids = super::super::geometry::grid_paths([0.0, 0.0], 1.0, [96.0, 96.0]);
    assert!(grids.iter().any(|grid| grid.path.contains(" 97h")));
    assert!(grids.iter().all(|grid| !grid.path.contains("-95h")));
}
