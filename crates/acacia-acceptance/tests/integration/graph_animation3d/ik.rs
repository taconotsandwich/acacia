//! The inverse kinematics panel beside the Graph panel, whose settings name the
//! skeleton the panel solves on.

use acacia_animation3d_editor::ik_authoring::IkPanelView;
use acacia_editor_ui::dock::EditorDock;
use acacia_ui_api::UiElementId;

use crate::rig;

use super::*;

const PACKAGES: [&str; 3] = ["acacia-graph", "acacia-animation3d", "acacia-import-gltf"];
const SKELETON: &str = "acacia.animation3d.skeleton";

/// Import the rig, `root` and `joint` one unit above it, as an author imports it.
fn import_rig(temp: &tempfile::TempDir, app: &mut App, thread: &SessionThread) {
    let assets = temp.path().join("graph").join("assets");
    thread
        .handle()
        .with_session(move |session| {
            rig::write_rig(&assets, "rig", 1.0);
            let registered = session.register_asset("assets/rig.gltf");
            assert!(registered.is_success(), "{registered:?}");
            let imported = session.import_asset("assets/rig.gltf");
            assert!(imported.is_success(), "{imported:?}");
        })
        .unwrap();
    run_until_idle(app);
}

fn skeleton(thread: &SessionThread) -> String {
    let snapshot = thread.handle().read().snapshot;
    let asset = snapshot
        .assets
        .iter()
        .find(|asset| asset.kind == SKELETON && asset.path.contains("/rig."));
    asset.unwrap().id.clone()
}

fn view(thread: &SessionThread) -> IkPanelView {
    thread
        .handle()
        .read()
        .snapshot
        .extensions
        .get::<IkPanelView>()
        .cloned()
        .expect("the panel is open")
}

/// The dock leaf with `panel` among its tabs.
fn leaf_of(app: &App, panel: &str) -> usize {
    let dock = app.world.resource::<EditorDock>();
    let leaves = &dock.frames.get(&0).unwrap().leaves;
    leaves
        .iter()
        .position(|leaf| leaf.tabs.iter().any(|tab| tab.panel_id == panel))
        .unwrap()
}

fn find(
    app: &App,
    entity: acacia_core::Entity,
    view: &str,
    key: &str,
    local: &str,
) -> Option<UiElementId> {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    document.collection_item_handle(
        document.element_handle(view).unwrap(),
        &acacia_ui_mount::UiSelectionKey::Text(key.into()),
        local,
    )
}

fn shown(app: &App, entity: acacia_core::Entity, element: UiElementId) -> bool {
    let store = app.world.resource::<UiDocumentStore>();
    let document = store.get(entity).unwrap();
    acacia_ui_mount::presentation_element_rect(&app.world, document, element)
        .is_ok_and(|rect| rect.width.get() > 0.0 && rect.height.get() > 0.0)
}

/// What the panel says is wrong, as it says it.
fn issues(app: &App, entity: acacia_core::Entity) -> Vec<String> {
    (0..)
        .map_while(|index| find(app, entity, "ik-issues", &index.to_string(), "ik-issue"))
        .map(|row| text_of(app, entity, row))
        .collect()
}

/// A control of the Graph panel's row for the skeleton setting.
fn skeleton_row(
    app: &App,
    entity: acacia_core::Entity,
    thread: &SessionThread,
    local: &str,
) -> UiElementId {
    let key = property_key(document(thread).id, Keys::PROPERTY_SKELETON);
    find(app, entity, "graph-settings", &key, local)
        .unwrap_or_else(|| panic!("no {local} in the settings row"))
}

/// Press `element` and let the pointer go away from it.
fn press(app: &mut App, entity: acacia_core::Entity, element: UiElementId) {
    let at = center(app, entity, element);
    click_at(app, at);
    pointer_frame(app, [0.0, 0.0], false);
    run_until_idle(app);
}

/// The panel has no picker of its own because the default dock keeps the graph's
/// settings on screen beside it.
#[test]
fn the_skeleton_is_chosen_in_the_graphs_settings_beside_the_open_panel() {
    let (temp, mut app, thread, entity, _source) = fixture_packages(&PACKAGES);
    import_rig(&temp, &mut app, &thread);
    // The graph over the panel, in the leaves the default dock gives them.
    assert_ne!(leaf_of(&app, "graph"), leaf_of(&app, "animation"));
    show(&mut app, "assets", "animation");
    created(&mut app, &thread, Keys::NODE_IK_CHAIN);
    let offer = element(&app, entity, "ik-edit");
    assert!(shown(&app, entity, offer));
    let at = center(&app, entity, offer);
    click_at(&mut app, at);

    let (row, open) = (
        skeleton_row(&app, entity, &thread, "graph-property-asset"),
        element(&app, entity, "ik-panel"),
    );
    assert!(shown(&app, entity, row) && shown(&app, entity, open));
    let (row, open) = (rect(&app, entity, row), rect(&app, entity, open));
    assert!(row[1] + row[3] <= open[1], "{row:?} {open:?}");
    let needs = "Choose the skeleton in this graph's settings.".to_owned();
    assert!(
        issues(&app, entity).contains(&needs),
        "{:?}",
        issues(&app, entity)
    );
    let reference = skeleton_row(&app, entity, &thread, "graph-property-reference");
    assert_eq!(text_of(&app, entity, reference), "None");

    let skeleton = skeleton(&thread);
    let picker = skeleton_row(&app, entity, &thread, "graph-property-asset");
    press(&mut app, entity, picker);
    let option = find(
        &app,
        entity,
        "field-options",
        &format!("value\n{skeleton}"),
        "field-option",
    );
    press(
        &mut app,
        entity,
        option.unwrap_or_else(|| panic!("no option {skeleton}")),
    );
    assert_eq!(view(&thread).skeleton.unwrap().to_string(), skeleton);
    let reference = skeleton_row(&app, entity, &thread, "graph-property-reference");
    assert!(text_of(&app, entity, reference).contains("rig"));
    assert!(
        !issues(&app, entity)
            .iter()
            .any(|issue| issue.contains("skeleton"))
    );
    app.shutdown().unwrap();
    thread.stop().unwrap();
}
