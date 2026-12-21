//! A fixture domain's node edits a reference, a list of references and an ordered
//! list through the shared reference and list controls, and fields its schema
//! declares without a default through the same controls.

use super::*;
use acacia_graph_editor::session::GraphEditing;

const NIL: &str = "00000000-0000-0000-0000-000000000000";
const ROW: &str = "property:22222222-2222-4222-8222-222222222222";

fn fixture() -> (
    tempfile::TempDir,
    App,
    SessionThread,
    acacia_core::Entity,
    std::path::PathBuf,
) {
    let properties = format!(
        "[nodes.properties.reference]\n\
         kind = \"asset\"\n\
         value = {{ asset = \"{NIL}\" }}\n\n\
         [nodes.properties.references]\n\
         kind = \"list\"\n\
         value = {{ element_type = \"acacia.test.reference\", values = [\
         {{ kind = \"asset\", value = {{ asset = \"{NIL}\" }} }}] }}\n\n\
         [nodes.properties.sequence]\n\
         kind = \"list\"\n\
         value = {{ element_type = \"acacia.graph.float\", values = [\
         {{ kind = \"f64\", value = 1.5 }}, \
         {{ kind = \"f64\", value = 2.5 }}, \
         {{ kind = \"f64\", value = 3.5 }}] }}\n\n\
         [nodes.properties.factor]"
    );
    let authored = std::str::from_utf8(RICH)
        .unwrap()
        .replace("[nodes.properties.factor]", &properties);
    let (temp, mut app, thread, entity, source) = project_fixture_source(authored.as_bytes());
    // At the default pan the node's last rows fall under the panel's footer.
    thread
        .handle()
        .with_session(|session| session.graphs_mut().set_graph_viewport([-200.0, -300.0], 1.0))
        .unwrap();
    run_until_idle(&mut app);
    (temp, app, thread, entity, source)
}

fn asset_id(thread: &SessionThread) -> String {
    thread.handle().read().snapshot.selected_asset_id.clone()
}

pub(super) fn center(app: &App, entity: acacia_core::Entity, element: acacia_core::Entity) -> [f32; 2] {
    let bounds = rect(app, entity, element);
    [bounds[0] + bounds[2] / 2.0, bounds[1] + bounds[3] / 2.0]
}

pub(super) fn control(app: &App, entity: acacia_core::Entity, row: &str, id: &str) -> [f32; 2] {
    center(
        app,
        entity,
        item(app, entity, "graph-items", &format!("{ROW}:{row}"), id),
    )
}

pub(super) fn is_open(app: &App, entity: acacia_core::Entity) -> bool {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let views = acacia_ui_mount::UIWorldViews::new(&app.world);
    let popup = document.element_handle(&app.world, "field-picker-popup").unwrap();
    views
        .tree(document)
        .is_open_popup(document.resolve(&app.world, popup).unwrap())
}

fn open_picker(app: &mut App, entity: acacia_core::Entity, row: &str) {
    open_filtered_picker(app, entity, row, "example");
}

pub(super) fn open_filtered_picker(app: &mut App, entity: acacia_core::Entity, row: &str, filter: &str) {
    let point = control(app, entity, row, "graph-property-asset");
    click_at(app, point);
    assert!(is_open(app, entity), "picker did not open on {row:?}");
    let source = {
        let store = app.world.resource::<UIDocumentStore>();
        let document = store.get(entity).unwrap();
        let node = document
            .resolve(
                &app.world,
                document.element_handle(&app.world, "picker-filter").unwrap(),
            )
            .unwrap();
        acacia_ui_mount::UIActionSource::new(&app.world, document, node)
    };
    type_field(app, entity, &source, filter);
}

pub(super) fn option(app: &App, entity: acacia_core::Entity, value: &str) -> [f32; 2] {
    center(
        app,
        entity,
        item(app, entity, "field-options", &format!("value\n{value}"), "field-option"),
    )
}

fn reference_label(app: &App, entity: acacia_core::Entity, row: &str) -> String {
    let element = item(
        app,
        entity,
        "graph-items",
        &format!("{ROW}:{row}"),
        "graph-property-reference",
    );
    let store = app.world.resource::<UIDocumentStore>();
    acacia_ui_mount::presentation_text(&app.world, store.get(entity).unwrap(), element).unwrap()
}

/// The element values the rows of `sequence` show, in row order.
fn shown_sequence(app: &App, entity: acacia_core::Entity) -> Vec<String> {
    shown_list(app, entity, "sequence")
}

fn shown_list(app: &App, entity: acacia_core::Entity, list: &str) -> Vec<String> {
    let store = app.world.resource::<UIDocumentStore>();
    let document = store.get(entity).unwrap();
    let view = document.element_handle(&app.world, "graph-items").unwrap();
    (0..)
        .map_while(|index| {
            document.collection_item_handle(
                &app.world,
                view,
                &acacia_ui_mount::UISelectionKey::Text(format!("{ROW}:{list}\n{index}")),
                "graph-property-value",
            )
        })
        .map(|element| acacia_ui_mount::presentation_text(&app.world, document, element).unwrap())
        .collect()
}

pub(super) fn undo(thread: &SessionThread) {
    thread.handle().command(|session| session.undo()).unwrap();
}

fn external_edit(thread: &SessionThread) {
    thread
        .handle()
        .command(|session| {
            session
                .graphs_mut()
                .set_graph_node_property_by_text(SOURCE, "factor", "0.2")
                .0
        })
        .unwrap();
}

const BLANK_CLIP: &str = "acacia.test.a_clip";
const BLANK_SLOT: &str = "acacia.test.b_slot";
const BLANK_STEPS: &str = "acacia.test.c_steps";

/// The fixture once the source node's schema declares three required fields the
/// node does not hold, each with a blank and no default.
fn declared_fixture() -> (
    tempfile::TempDir,
    App,
    SessionThread,
    acacia_core::Entity,
    std::path::PathBuf,
) {
    use acacia_graph::{
        DynamicPortPolicy, GraphAssetValue, GraphCapabilities, GraphListValue, GraphSchema, GraphValue,
        NodeCapabilities, NodeKindDescriptor, PropertyDescriptor, descriptor,
    };

    let property = |key: &str, label: &str, blank, element| PropertyDescriptor {
        reference: descriptor(key).unwrap(),
        display_name: label.to_string(),
        value_type: descriptor("acacia.test.field").unwrap(),
        default_value: None,
        required: true,
        choices: Vec::new(),
        blank: Some(blank),
        element,
        choice_source: None,
    };
    let schema = GraphSchema {
        settings: Vec::new(),
        variable_types: Vec::new(),
        point_surfaces: Vec::new(),
        node_previews: Vec::new(),
        subgraphs: Vec::new(),
        domain: descriptor("acacia.test").unwrap(),
        version: 1,
        capabilities: GraphCapabilities::empty(),
        types: Vec::new(),
        edges: Vec::new(),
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
                    BLANK_CLIP,
                    "Clip",
                    GraphValue::Asset(GraphAssetValue {
                        asset: acacia_core::AssetId::NIL,
                        expected: None,
                    }),
                    None,
                ),
                property(BLANK_SLOT, "Slot", GraphValue::String(String::new()), None),
                property(
                    BLANK_STEPS,
                    "Steps",
                    GraphValue::List(GraphListValue {
                        element_type: descriptor("acacia.test.step").unwrap(),
                        values: Vec::new(),
                    }),
                    Some(GraphValue::F64(1.5)),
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
    };
    let (temp, mut app, thread, entity, source) = fixture();
    thread
        .handle()
        .command(|session| session.graphs_mut().replace_graph_schemas(vec![schema], None))
        .unwrap();
    run_until_idle(&mut app);
    (temp, app, thread, entity, source)
}

/// The required properties the session reports the source node as lacking.
fn missing(thread: &SessionThread) -> Vec<String> {
    let mut missing = thread
        .handle()
        .with_session(|session| {
            session
                .graphs()
                .graph_snapshot()
                .unwrap()
                .diagnostics
                .iter()
                .filter(|diagnostic| diagnostic.code == "graph.required_property")
                .map(|diagnostic| diagnostic.property.as_ref().unwrap().key.to_string())
                .collect::<Vec<_>>()
        })
        .unwrap();
    missing.sort();
    missing
}

#[test]
fn a_declared_reference_without_a_default_picks_and_clears_to_unset_one_undo_each() {
    let (_temp, mut app, thread, entity, source) = declared_fixture();
    let before = std::fs::read(&source).unwrap();
    let asset = asset_id(&thread);
    assert_eq!(reference_label(&app, entity, BLANK_CLIP), "None");
    assert_eq!(missing(&thread), [BLANK_CLIP, BLANK_SLOT, BLANK_STEPS]);

    open_picker(&mut app, entity, BLANK_CLIP);
    let point = option(&app, entity, &asset);
    click_at(&mut app, point);
    assert!(!is_open(&app, entity));
    let picked = std::fs::read_to_string(&source).unwrap();
    assert!(picked.contains(&asset), "{picked}");
    let label = reference_label(&app, entity, BLANK_CLIP);
    assert!(label.contains("example"), "{label}");
    assert_eq!(missing(&thread), [BLANK_SLOT, BLANK_STEPS]);

    undo(&thread);
    run_until_idle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), before);
    assert_eq!(reference_label(&app, entity, BLANK_CLIP), "None");
    assert_eq!(missing(&thread), [BLANK_CLIP, BLANK_SLOT, BLANK_STEPS]);

    open_picker(&mut app, entity, BLANK_CLIP);
    let point = option(&app, entity, &asset);
    click_at(&mut app, point);
    let picked = std::fs::read(&source).unwrap();
    open_picker(&mut app, entity, BLANK_CLIP);
    let point = option(&app, entity, "");
    click_at(&mut app, point);
    assert!(!is_open(&app, entity));
    let cleared = std::fs::read_to_string(&source).unwrap();
    assert!(!cleared.contains(BLANK_CLIP), "{cleared}");
    assert_eq!(reference_label(&app, entity, BLANK_CLIP), "None");
    assert_eq!(missing(&thread), [BLANK_CLIP, BLANK_SLOT, BLANK_STEPS]);

    undo(&thread);
    assert_eq!(std::fs::read(&source).unwrap(), picked);
    assert_eq!(missing(&thread), [BLANK_SLOT, BLANK_STEPS]);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn a_declared_string_without_a_default_edits_from_an_empty_field_with_one_undo() {
    let (_temp, mut app, thread, entity, source) = declared_fixture();
    let before = std::fs::read(&source).unwrap();
    let point = control(&app, entity, BLANK_SLOT, "graph-property-value");
    editing::type_at(&mut app, point, "Upper Body");
    viewport::keys(&mut app, &[("Enter", true), ("Enter", false)]);
    run_until_idle(&mut app);
    let typed = std::fs::read_to_string(&source).unwrap();
    assert!(typed.contains("Upper Body"), "{typed}");
    assert_eq!(missing(&thread), [BLANK_CLIP, BLANK_STEPS]);

    undo(&thread);
    assert_eq!(std::fs::read(&source).unwrap(), before);
    assert_eq!(missing(&thread), [BLANK_CLIP, BLANK_SLOT, BLANK_STEPS]);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn an_empty_declared_list_gets_its_first_element_from_the_add_button_with_one_undo() {
    let (_temp, mut app, thread, entity, source) = declared_fixture();
    let before = std::fs::read(&source).unwrap();
    assert!(shown_list(&app, entity, BLANK_STEPS).is_empty());

    let point = control(&app, entity, BLANK_STEPS, "graph-list-add");
    click_at(&mut app, point);
    assert_eq!(shown_list(&app, entity, BLANK_STEPS), ["1.5"]);
    assert_ne!(std::fs::read(&source).unwrap(), before);
    assert_eq!(missing(&thread), [BLANK_CLIP, BLANK_SLOT]);

    undo(&thread);
    run_until_idle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), before);
    assert!(shown_list(&app, entity, BLANK_STEPS).is_empty());
    assert_eq!(missing(&thread), [BLANK_CLIP, BLANK_SLOT, BLANK_STEPS]);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn a_reference_field_picks_and_clears_through_the_shared_popup_one_undo_each() {
    let (_temp, mut app, thread, entity, source) = fixture();
    let before = std::fs::read(&source).unwrap();
    let asset = asset_id(&thread);
    assert_eq!(reference_label(&app, entity, "reference"), "None");

    open_picker(&mut app, entity, "reference");
    let point = option(&app, entity, &asset);
    click_at(&mut app, point);
    assert!(!is_open(&app, entity));
    let picked = std::fs::read_to_string(&source).unwrap();
    assert!(picked.contains(&asset), "{picked}");
    let label = reference_label(&app, entity, "reference");
    assert!(label.contains("example"), "{label}");

    undo(&thread);
    run_until_idle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), before);
    assert_eq!(reference_label(&app, entity, "reference"), "None");

    open_picker(&mut app, entity, "reference");
    let point = option(&app, entity, &asset);
    click_at(&mut app, point);
    let picked = std::fs::read(&source).unwrap();
    open_picker(&mut app, entity, "reference");
    let point = option(&app, entity, "");
    click_at(&mut app, point);
    assert!(!is_open(&app, entity));
    let cleared = std::fs::read_to_string(&source).unwrap();
    assert!(!cleared.contains(&asset), "{cleared}");
    assert_eq!(reference_label(&app, entity, "reference"), "None");

    undo(&thread);
    assert_eq!(std::fs::read(&source).unwrap(), picked);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn a_list_of_references_picks_each_element_through_the_shared_popup() {
    let (_temp, mut app, thread, entity, source) = fixture();
    let before = std::fs::read(&source).unwrap();
    let asset = asset_id(&thread);

    open_picker(&mut app, entity, "references\n0");
    let point = option(&app, entity, &asset);
    click_at(&mut app, point);
    assert!(!is_open(&app, entity));
    let picked = std::fs::read_to_string(&source).unwrap();
    assert!(picked.contains(&asset), "{picked}");
    let label = reference_label(&app, entity, "references\n0");
    assert!(label.contains("example"), "{label}");
    assert_eq!(reference_label(&app, entity, "reference"), "None");

    undo(&thread);
    assert_eq!(std::fs::read(&source).unwrap(), before);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn list_buttons_reorder_add_and_remove_with_one_undo_each() {
    let (_temp, mut app, thread, entity, source) = fixture();
    let before = std::fs::read(&source).unwrap();
    assert_eq!(shown_sequence(&app, entity), ["1.5", "2.5", "3.5"]);

    let edits: [(&str, &str, &[&str]); 4] = [
        ("sequence\n2", "graph-list-up", &["1.5", "3.5", "2.5"]),
        ("sequence\n0", "graph-list-down", &["2.5", "1.5", "3.5"]),
        ("sequence\n1", "graph-list-remove", &["1.5", "3.5"]),
        ("sequence", "graph-list-add", &["1.5", "2.5", "3.5", "3.5"]),
    ];
    for (row, button, expected) in edits {
        let point = control(&app, entity, row, button);
        click_at(&mut app, point);
        assert_eq!(shown_sequence(&app, entity), expected, "{button}");
        assert_ne!(std::fs::read(&source).unwrap(), before, "{button}");

        undo(&thread);
        run_until_idle(&mut app);
        assert_eq!(std::fs::read(&source).unwrap(), before, "{button}");
        assert_eq!(shown_sequence(&app, entity), ["1.5", "2.5", "3.5"]);
    }
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn a_list_element_commits_from_its_row_control_with_one_undo() {
    let (_temp, mut app, thread, entity, source) = fixture();
    let before = std::fs::read(&source).unwrap();
    let point = control(&app, entity, "sequence\n1", "graph-property-value");
    editing::type_at(&mut app, point, "9.5");
    viewport::keys(&mut app, &[("Enter", true), ("Enter", false)]);
    run_until_idle(&mut app);
    assert_eq!(shown_sequence(&app, entity), ["1.5", "9.5", "3.5"]);

    undo(&thread);
    assert_eq!(std::fs::read(&source).unwrap(), before);
    // A field shows what was typed until it gives up focus.
    focus_canvas(&mut app, entity);
    run_until_idle(&mut app);
    assert_eq!(shown_sequence(&app, entity), ["1.5", "2.5", "3.5"]);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn list_buttons_past_either_end_change_nothing() {
    let (_temp, mut app, thread, entity, source) = fixture();
    let before = std::fs::read(&source).unwrap();
    for (row, button) in [("sequence\n0", "graph-list-up"), ("sequence\n2", "graph-list-down")] {
        let point = control(&app, entity, row, button);
        click_at(&mut app, point);
        assert_eq!(std::fs::read(&source).unwrap(), before, "{button}");
    }
    assert_eq!(shown_sequence(&app, entity), ["1.5", "2.5", "3.5"]);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn a_list_edit_against_a_stale_revision_is_rejected() {
    let (_temp, mut app, thread, entity, source) = fixture();
    let point = control(&app, entity, "sequence\n2", "graph-list-up");
    // No frame runs between the press and the release, so the surface still
    // shows the revision the button was pressed against.
    pointer_frame(&mut app, point, true);
    external_edit(&thread);
    let external = std::fs::read(&source).unwrap();
    pointer_frame(&mut app, point, false);
    run_until_idle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), external);
    assert_eq!(shown_sequence(&app, entity), ["1.5", "2.5", "3.5"]);

    // The same click against the revision now shown lands.
    click_at(&mut app, point);
    assert_eq!(shown_sequence(&app, entity), ["1.5", "3.5", "2.5"]);
    app.shutdown().unwrap();
    thread.stop().unwrap();
}

#[test]
fn a_reference_pick_against_a_stale_revision_is_rejected_and_closes_the_popup() {
    let (_temp, mut app, thread, entity, source) = fixture();
    let asset = asset_id(&thread);
    open_picker(&mut app, entity, "reference");
    let point = option(&app, entity, &asset);
    pointer_frame(&mut app, point, true);
    external_edit(&thread);
    let external = std::fs::read(&source).unwrap();
    pointer_frame(&mut app, point, false);
    run_until_idle(&mut app);
    assert_eq!(std::fs::read(&source).unwrap(), external);
    assert_eq!(reference_label(&app, entity, "reference"), "None");
    assert!(!is_open(&app, entity));

    // An edit that lands while the popup stands open closes it the same way.
    open_picker(&mut app, entity, "reference");
    thread
        .handle()
        .command(|session| {
            session
                .graphs_mut()
                .set_graph_node_property_by_text(SOURCE, "factor", "0.3")
                .0
        })
        .unwrap();
    run_until_idle(&mut app);
    assert!(!is_open(&app, entity));

    // A pick against the revision now shown lands.
    open_picker(&mut app, entity, "reference");
    let point = option(&app, entity, &asset);
    click_at(&mut app, point);
    let picked = std::fs::read_to_string(&source).unwrap();
    assert!(picked.contains(&asset), "{picked}");
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
