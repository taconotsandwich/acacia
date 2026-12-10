use std::sync::Arc;

use acacia_app::App;
use acacia_editor::session::EditorSession;
use acacia_editor_host::session_thread::SessionThread;
use acacia_editor_ui::{elements::Elements, panels::ShellPanel, surfaces::EditorSurfaces};
use acacia_ui_api::{UiLengthPercentage, UiPresentationCommandData, UiPropertyValueData};
use acacia_ui_mount::{
    MountedUiInstance, UiDocumentStore,
    systems::{layout::ui_layout_system, style::ui_style_resolution_system},
};
use acacia_ui_script::{
    UiActionEvent, UiPresentationCommands, UiPresentationSnapshot, UiScriptActionCursor, UiScriptCommandResults,
    ui_script_action_publish_system, ui_script_command_system, ui_script_snapshot_system,
};

use super::{GameUi, publish_stage_geometry};
use crate::designer::StageTransform;

#[test]
fn handle_preview_with_surfaces_returns_none_for_unhandled_event() {
    crate::initialize_editor_registry();
    let mut app = App::new();
    app.world.insert_resource(UiDocumentStore::new());
    app.world.insert_resource(UiPresentationCommands::new());
    app.world.insert_resource(UiPresentationSnapshot::new());
    app.world.insert_resource(UiScriptActionCursor::new());
    app.world.insert_resource(UiScriptCommandResults::default());
    app.world.register_event::<UiActionEvent>();

    let doc = acacia_editor_test_support::ui_documents::document(
        r#"<html><body><div id="box" acacia-on="layout"></div></body></html>"#,
    );
    let canvas = app.world.spawn();
    app.world
        .resource_mut::<UiDocumentStore>()
        .insert(canvas, MountedUiInstance::new(Arc::new(doc), None));
    ui_style_resolution_system(&mut app.world);
    ui_layout_system(&mut app.world);
    ui_script_action_publish_system(&mut app.world);

    let event = app
        .world
        .read_events::<UiActionEvent>()
        .expect("layout action published")
        .first()
        .expect("layout action event present")
        .clone();
    let thread = SessionThread::spawn(EditorSession::default).unwrap();
    let session = thread.handle();
    let mut panel = GameUi {
        active: true,
        ..GameUi::default()
    };
    let mut surfaces = EditorSurfaces::default();
    assert!(
        panel
            .handle_preview_with_surfaces(&event, [0.0, 0.0, 400.0, 300.0], &mut surfaces, &session)
            .is_none()
    );
}

#[test]
fn publish_stage_geometry_places_frame_with_one_pixel_border() {
    let mut app = App::new();
    app.world.insert_resource(UiDocumentStore::new());
    app.world.insert_resource(UiPresentationCommands::new());
    app.world.insert_resource(UiPresentationSnapshot::new());
    app.world.insert_resource(UiScriptActionCursor::new());
    app.world.insert_resource(UiScriptCommandResults::default());

    let doc = acacia_editor_test_support::ui_documents::document(
        r#"<html><body><div id="ui-designer-canvas-frame"></div></body></html>"#,
    );
    let canvas = app.world.spawn();
    let mounted = MountedUiInstance::new(Arc::new(doc), None);
    let instance = mounted.document_instance();
    app.world.resource_mut::<UiDocumentStore>().insert(canvas, mounted);

    let mut elements = Elements::default();
    elements.mount(instance, 1, app.world.resource_mut::<UiPresentationCommands>());
    ui_script_command_system(&mut app.world);
    ui_script_snapshot_system(&mut app.world);
    elements.poll(&app.world.resource::<UiPresentationSnapshot>());
    let frame_el = elements
        .get("ui-designer-canvas-frame")
        .expect("frame element resolved");

    let mut commands = UiPresentationCommands::new();
    let stage = StageTransform {
        viewport: [0.0, 0.0, 400.0, 300.0],
        reference: [300.0, 200.0],
        origin: [10.0, 20.0],
        scale: 1.0,
    };
    publish_stage_geometry(&mut commands, &elements, stage);

    let left_prop = acacia_ui_style::longhand_id("left").unwrap();
    let top_prop = acacia_ui_style::longhand_id("top").unwrap();
    let mut found_left = None;
    let mut found_top = None;
    for cmd in commands.commands() {
        if let Ok(UiPresentationCommandData::TrySet(set)) = cmd.data()
            && set.element == frame_el
        {
            if set.property == left_prop {
                found_left = Some(set.value);
            } else if set.property == top_prop {
                found_top = Some(set.value);
            }
        }
    }
    assert_eq!(
        found_left.expect("left property set on frame").data(),
        Ok(UiPropertyValueData::LengthPercentage(UiLengthPercentage::px(9.0)))
    );
    assert_eq!(
        found_top.expect("top property set on frame").data(),
        Ok(UiPropertyValueData::LengthPercentage(UiLengthPercentage::px(19.0)))
    );
}
