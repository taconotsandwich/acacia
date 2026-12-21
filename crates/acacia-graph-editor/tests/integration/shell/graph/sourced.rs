//! A field a domain declares as choosing from what another field's asset offers,
//! through the panel's rows, picker and menu. The hook stands in for a package's
//! editor, and what it offers names the file it was asked to read.

use acacia_editor::dock::controller::DockWindow;
use acacia_graph::{
    ConnectionDecision, DynamicPortPolicy, GraphAssetValue, GraphCapabilities, GraphChoice, GraphDiagnostic,
    GraphDocument, GraphSchema, GraphValue, NodeCapabilities, NodeKindDescriptor, PropertyChoiceSource,
    PropertyDescriptor, descriptor,
};
use acacia_graph_editor::graph_surface::GraphSurfaceState;
use acacia_graph_editor::session::GraphEditing;
use acacia_graph_editor::session::schemas::GraphChoiceRequest;
use acacia_graph_editor::session::schemas::GraphConnectionProposal;
use acacia_graph_editor::session::schemas::{GraphSchemaHookError, GraphSchemaHooks};
use acacia_graph_editor::snapshot::GraphSnapshot;

use super::fields::{center, control, is_open, open_filtered_picker, option, undo};
use super::*;

const CLIP: &str = "acacia.test.a_clip";
const NAME: &str = "acacia.test.b_name";
const CLIP_TYPE: &str = "acacia.test.clip";
const WALK: &str = "assets/graphs/walk.acaciadata";
const SOUND: &str = "assets/graphs/sound.acaciadata";
const EXAMPLE: &str = "assets/graphs/example.acaciadata";

#[derive(Debug)]
struct OffersWhatItReads;

impl GraphSchemaHooks for OffersWhatItReads {
    fn connections(
        &self,
        _graph: &GraphDocument,
        proposals: &[GraphConnectionProposal<'_>],
    ) -> Result<Vec<ConnectionDecision>, GraphSchemaHookError> {
        Ok(vec![ConnectionDecision::Allowed; proposals.len()])
    }

    fn validate(&self, _domain: &str, _graph: &GraphDocument) -> Result<Vec<GraphDiagnostic>, GraphSchemaHookError> {
        Ok(Vec::new())
    }

    fn property_choices(&self, request: &GraphChoiceRequest) -> Result<Vec<GraphChoice>, GraphSchemaHookError> {
        assert_eq!(request.source, "names");
        Ok(request
            .files
            .iter()
            .map(|file| {
                let stem = file.file_stem().unwrap().to_str().unwrap();
                GraphChoice {
                    value: format!("{stem}.first"),
                    label: format!("{stem} first"),
                }
            })
            .collect())
    }
}

fn schema() -> GraphSchema {
    let property = |key: &str, label: &str, blank, choice_source| PropertyDescriptor {
        reference: descriptor(key).unwrap(),
        display_name: label.to_string(),
        value_type: descriptor("acacia.test.field").unwrap(),
        default_value: None,
        required: true,
        choices: Vec::new(),
        blank: Some(blank),
        element: None,
        choice_source,
    };
    GraphSchema {
        domain: descriptor("acacia.test").unwrap(),
        version: 1,
        capabilities: GraphCapabilities::empty(),
        types: Vec::new(),
        edges: Vec::new(),
        settings: Vec::new(),
        variable_types: Vec::new(),
        point_surfaces: Vec::new(),
        node_previews: Vec::new(),
        subgraphs: Vec::new(),
        nodes: vec![NodeKindDescriptor {
            reference: descriptor("acacia.test.node.source").unwrap(),
            version: 1,
            title: "Source".to_string(),
            category: "Test".to_string(),
            icon: None,
            search_terms: Vec::new(),
            documentation: None,
            ports: Vec::new(),
            properties: vec![
                property(
                    CLIP,
                    "Clip",
                    GraphValue::Asset(GraphAssetValue {
                        asset: acacia_core::AssetId::NIL,
                        expected: Some(descriptor(CLIP_TYPE).unwrap()),
                    }),
                    None,
                ),
                property(
                    NAME,
                    "Name",
                    GraphValue::String(String::new()),
                    Some(PropertyChoiceSource {
                        domain: "acacia.test".to_string(),
                        source: "names".to_string(),
                        from: vec![descriptor(CLIP).unwrap().key],
                        filter: None,
                        filter_from: None,
                    }),
                ),
            ],
            capabilities: NodeCapabilities::SELECTABLE,
            dynamic_ports: DynamicPortPolicy::None,
            semantic_parents: Vec::new(),
            view_key: None,
            instance_kind: None,
            ordered_children: false,
        }],
        templates: Vec::new(),
    }
}

/// The source node under the schema above, with a clip the field expects and a
/// sound it does not registered beside the graph.
fn fixture() -> (
    tempfile::TempDir,
    App,
    SessionThread,
    acacia_core::Entity,
    std::path::PathBuf,
) {
    let (temp, mut app, thread, entity, source) = project_fixture();
    let folder = source.parent().unwrap();
    std::fs::write(folder.join("walk.acaciadata"), format!("type = \"{CLIP_TYPE}\"\n")).unwrap();
    std::fs::write(folder.join("sound.acaciadata"), "type = \"acacia.test.sound\"\n").unwrap();
    for path in [WALK, SOUND] {
        thread
            .handle()
            .command(move |session| session.register_asset(path))
            .unwrap();
    }
    thread
        .handle()
        .command(|session| {
            session
                .graphs_mut()
                .replace_graph_schemas(vec![schema()], Some(Box::new(OffersWhatItReads)))
        })
        .unwrap();
    run_until_idle(&mut app);
    (temp, app, thread, entity, source)
}

fn asset_at(thread: &SessionThread, path: &str) -> String {
    thread
        .handle()
        .read()
        .snapshot
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .unwrap_or_else(|| panic!("{path} is registered"))
        .id
        .clone()
}

fn shown(app: &App, entity: acacia_core::Entity, row: &str, id: &str) -> bool {
    let element = item(app, entity, "graph-items", &format!("property:{SOURCE}:{row}"), id);
    let store = app.world.resource::<UIDocumentStore>();
    !acacia_ui_mount::presentation_hidden(&app.world, store.get(entity).unwrap(), element).unwrap()
}

fn offered(app: &App, entity: acacia_core::Entity, value: &str) -> bool {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    document
        .collection_item_handle(
            &app.world,
            document.element_handle(&app.world, "field-options").unwrap(),
            &acacia_ui_mount::UISelectionKey::Text(format!("value\n{value}")),
            "field-option",
        )
        .is_some()
}

fn pick(app: &mut App, entity: acacia_core::Entity, asset: &str) {
    open_filtered_picker(app, entity, CLIP, "graphs");
    let point = option(app, entity, asset);
    click_at(app, point);
    assert!(!is_open(app, entity));
    run_until_idle(app);
}

fn name_value(thread: &SessionThread) -> Option<GraphValue> {
    let state = thread.handle().read();
    state
        .snapshot
        .graph_panel()
        .graph_editor
        .as_ref()
        .unwrap()
        .document
        .nodes
        .iter()
        .find(|node| node.id.to_string() == SOURCE)
        .unwrap()
        .properties
        .get(&descriptor(NAME).unwrap().key)
        .cloned()
}

#[test]
fn a_reference_picker_offers_only_the_assets_its_field_expects() {
    let (_temp, mut app, thread, entity, _source) = fixture();
    open_filtered_picker(&mut app, entity, CLIP, "graphs");

    assert!(offered(&app, entity, &asset_at(&thread, WALK)));
    assert!(!offered(&app, entity, &asset_at(&thread, SOUND)));
    assert!(!offered(&app, entity, &asset_at(&thread, EXAMPLE)));
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn a_sourced_field_is_typed_until_a_reference_is_picked_then_chooses_from_that_asset() {
    let (_temp, mut app, thread, entity, source) = fixture();
    assert!(shown(&app, entity, NAME, "graph-property-value"));
    assert!(!shown(&app, entity, NAME, "graph-property-enum"));

    pick(&mut app, entity, &asset_at(&thread, WALK));
    assert!(shown(&app, entity, NAME, "graph-property-enum"));
    assert!(!shown(&app, entity, NAME, "graph-property-value"));
    let picked = std::fs::read(&source).unwrap();

    let point = control(&app, entity, NAME, "graph-property-enum");
    focus_canvas(&mut app, entity);
    click_at(&mut app, point);
    let menu = thread
        .handle()
        .with_services(|services| services.domain::<GraphSurfaceState>().menu_view(&DockWindow::Main))
        .unwrap();
    assert!(menu.enum_open);
    let options: Vec<_> = menu
        .enum_options
        .iter()
        .map(|option| (option.value.as_str(), option.label.as_str()))
        .collect();
    assert_eq!(options, [("walk.first", "walk first")]);

    let element = item(&app, entity, "graph-enum-popup", "walk.first", "graph-enum-option");
    let point = center(&app, entity, element);
    click_at(&mut app, point);
    run_until_idle(&mut app);
    assert_eq!(name_value(&thread), Some(GraphValue::String("walk.first".to_string())));
    assert!(
        thread
            .handle()
            .read()
            .snapshot
            .graph_panel()
            .graph_editor
            .as_ref()
            .unwrap()
            .diagnostics
            .is_empty()
    );
    let chosen = std::fs::read_to_string(&source).unwrap();
    assert!(chosen.contains("walk.first"), "{chosen}");

    undo(&thread);
    run_until_idle(&mut app);
    assert_eq!(name_value(&thread), None);
    assert_eq!(std::fs::read(&source).unwrap(), picked);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn the_open_control_appears_with_a_reference_and_shows_that_asset() {
    let (_temp, mut app, thread, entity, _source) = fixture();
    assert!(!shown(&app, entity, CLIP, "graph-property-open"));

    let walk = asset_at(&thread, WALK);
    pick(&mut app, entity, &walk);
    assert!(shown(&app, entity, CLIP, "graph-property-open"));

    let point = control(&app, entity, CLIP, "graph-property-open");
    click_at(&mut app, point);
    run_until_idle(&mut app);
    assert_eq!(thread.handle().read().snapshot.selected_asset_id, walk);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
