use std::sync::Arc;

use acacia_app::App;
use acacia_editor::session::EditorSession;
use acacia_editor_host::session_thread::SessionThread;
use acacia_editor_ui::{panels::ShellPanel, surfaces::EditorSurfaces};
use acacia_ui_api::{UIBindingId, UIPresentationCommandData, UIValueData};
use acacia_ui_mount::{
    MountedUIInstance, UIDocumentStore,
    systems::{layout::ui_layout_system, style::ui_style_resolution_system},
};
use acacia_ui_script::{
    UIActionEvent, UIPresentationCommands, UIPresentationSnapshot, UIScriptActionCursor, UIScriptCommandResults,
    ui_script_action_publish_system, ui_script_command_system,
};
use acacia_ui_style::LengthPercentageAuto;

use super::{GameUI, publish_stage_geometry};
use crate::designer::StageTransform;

#[test]
fn handle_preview_with_surfaces_returns_none_for_unhandled_event() {
    crate::initialize_editor_registry();
    let mut app = App::new();
    app.world.insert_resource(UIDocumentStore::new());
    app.world.insert_resource(UIPresentationCommands::new());
    app.world.insert_resource(UIPresentationSnapshot::new());
    app.world.insert_resource(UIScriptActionCursor::new());
    app.world.insert_resource(UIScriptCommandResults::default());
    app.world.register_event::<UIActionEvent>();

    let doc = acacia_editor_test_support::ui_documents::document(
        r#"<!DOCTYPE html><html><body><div id="box"></div></body></html>"#,
    );
    let canvas = app.world.spawn();
    app.world
        .resource_mut::<UIDocumentStore>()
        .insert(canvas, MountedUIInstance::new(Arc::new(doc), None));
    ui_style_resolution_system(&mut app.world);
    ui_layout_system(&mut app.world);
    {
        let store = app.world.resource::<UIDocumentStore>();
        let state = store.get(canvas).unwrap();
        let node = state.find_authored_node("box").unwrap();
        let source = acacia_ui_mount::UIActionSource::new(state, node);
        let mut queue = app
            .world
            .resources()
            .borrow_mut::<acacia_events::EngineEventQueue>()
            .unwrap();
        let mut sink = acacia_ui_mount::UIActionSink::new(&mut queue);
        assert!(sink.push(
            canvas,
            source,
            0,
            acacia_ui_api::UIEventId::Reset.at(acacia_ui_api::UIEventPhase::End),
            acacia_ui_api::UIActionModifiers::EMPTY,
            acacia_ui_api::UIActionPayload::new(acacia_ui_api::UIActionPayloadData::None),
        ));
    }
    ui_script_action_publish_system(&mut app.world);

    let event = app
        .world
        .read_events::<UIActionEvent>()
        .expect("reset action published")
        .first()
        .expect("reset action event present")
        .clone();
    let thread = SessionThread::spawn(EditorSession::default).unwrap();
    let session = thread.handle();
    let mut panel = GameUI {
        active: true,
        ..GameUI::default()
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
    app.world.insert_resource(UIDocumentStore::new());
    app.world.insert_resource(UIPresentationCommands::new());
    app.world.insert_resource(UIPresentationSnapshot::new());
    app.world.insert_resource(UIScriptActionCursor::new());
    app.world.insert_resource(UIScriptCommandResults::default());

    let doc = acacia_editor_test_support::ui_documents::document(concat!(
        "<!DOCTYPE html><html><head><style>",
        ".ui-designer-canvas-frame { position: absolute; ",
        "left: calc(var(--x, 0) * 1px); top: calc(var(--y, 0) * 1px); ",
        "width: calc(var(--w, 0) * 1px); height: calc(var(--h, 0) * 1px); }",
        "</style></head><body>",
        "<div id=\"ui-designer-canvas-frame\" class=\"ui-designer-canvas-frame\" ",
        "style=\"--x: 0; --y: 0; --w: 0; --h: 0\" ",
        "acacia-bind-style=\"--x: ui-designer-canvas-frame-x; --y: ui-designer-canvas-frame-y; ",
        "--w: ui-designer-canvas-frame-w; --h: ui-designer-canvas-frame-h\"></div>",
        "</body></html>",
    ));
    let canvas = app.world.spawn();
    let mounted = MountedUIInstance::new(Arc::new(doc), None);
    let instance = mounted.document_instance();
    app.world.resource_mut::<UIDocumentStore>().insert(canvas, mounted);

    let stage = StageTransform {
        viewport: [0.0, 0.0, 400.0, 300.0],
        reference: [300.0, 200.0],
        origin: [10.0, 20.0],
        scale: 1.0,
    };
    let commands = app.world.resource_mut::<UIPresentationCommands>();
    publish_stage_geometry(commands, instance, stage);

    let frame_x = UIBindingId::from_name("ui-designer-canvas-frame-x");
    let frame_y = UIBindingId::from_name("ui-designer-canvas-frame-y");
    let mut found_left = None;
    let mut found_top = None;
    for cmd in commands.commands() {
        if let Ok(UIPresentationCommandData::TrySetBinding(binding)) = cmd.data()
            && binding.document_instance == instance
        {
            if binding.binding == frame_x {
                found_left = Some(binding.value);
            } else if binding.binding == frame_y {
                found_top = Some(binding.value);
            }
        }
    }
    assert_eq!(found_left.expect("frame-x bound").data(), Ok(UIValueData::Number(9.0)));
    assert_eq!(found_top.expect("frame-y bound").data(), Ok(UIValueData::Number(19.0)));

    ui_script_command_system(&mut app.world);
    ui_style_resolution_system(&mut app.world);
    let store = app.world.resource::<UIDocumentStore>();
    let mounted = store.get(canvas).unwrap();
    let handle = mounted.element_handle("ui-designer-canvas-frame").unwrap();
    let index = mounted.resolve(handle).unwrap();
    let style = mounted.style(index);
    assert_eq!(style.inset.left, LengthPercentageAuto::Px(9.0));
    assert_eq!(style.inset.top, LengthPercentageAuto::Px(19.0));
}
