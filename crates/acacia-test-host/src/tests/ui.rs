use super::*;
use acacia_ecs::World;
use acacia_ui_mount::{UIDocumentStore, systems::*};
use acacia_window::{PRIMARY_WINDOW_ID, WindowInputFrames, WindowState};

fn fixture(scale_factor: f64) -> (World, BTreeMap<String, NodeRef>) {
    fixture_markup(
        scale_factor,
        r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
input { position: absolute; margin: 0; left: 8px; top: 8px; width: 32px; height: 32px; }
</style></head><body><input id="choice" type="checkbox"></body></html>"#,
    )
}

fn fixture_markup(scale_factor: f64, markup: &str) -> (World, BTreeMap<String, NodeRef>) {
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[]).unwrap();
    let document = acacia_ui_compiler::compile_ui_document("test.html", markup, &manifest).unwrap();
    let mounted = build_canvas_state_from_doc(
        &document,
        None,
        UICanvasBuildConfig {
            mode: acacia_ui_mount::RenderMode::ScreenSpaceOverlay,
            scale_mode: acacia_ui_mount::CanvasScaleMode::ConstantPixelSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_layer: 1,
            sort_order: 0,
            target_camera: None,
            world_placement: None,
            reference_resolution: [200.0, 200.0],
            screen_match_mode: acacia_ui_mount::CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: true,
            face_camera: false,
            clock: acacia_ui_mount::ClockId::REAL,
        },
    );
    let mut world = World::new();
    world.insert_resource(WindowState {
        width: 200,
        height: 200,
        scale_factor,
        ..Default::default()
    });
    world.insert_resource(acacia_window::WindowCommands::default());
    world.insert_resource(WindowInputFrames::default());
    world.insert_resource(acacia_input::InputResource::new());
    world.insert_resource(acacia_events::EngineEventQueue::new());
    world.register_event::<acacia_ui_script::UIActionEvent>();
    world.insert_resource(UIDocumentStore::new());
    world.insert_resource(acacia_ui_text::FontSystem::new());
    let canvas = world.spawn();
    let node = NodeRef::from_uuid(world.assign_id(canvas));
    world.resource_mut::<UIDocumentStore>().insert(canvas, mounted);
    ui_frame_context_system(&mut world);
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    (world, BTreeMap::from([("Hud".into(), node)]))
}

#[test]
fn semantic_click_uses_production_window_routing_and_reports_real_state() {
    for scale in [1.0, 2.0] {
        let (mut world, aliases) = fixture(scale);
        let inspect = |world: &World, value| {
            resolve(
                world,
                &aliases,
                &UITestTarget::fixture("Hud", "choice"),
                UITestAction::ExpectChecked { value },
            )
        };
        inspect(&world, false).unwrap();
        let failure = inspect(&world, true).unwrap_err();
        assert_eq!(failure.expected.as_deref(), Some(&serde_json::json!(true)));
        assert_eq!(failure.actual.as_deref(), Some(&serde_json::json!(false)));
        let commands = resolve(
            &world,
            &aliases,
            &UITestTarget::fixture("Hud", "choice"),
            UITestAction::Click,
        )
        .unwrap();
        let mut pending = acacia_input::injection::PendingInput::default();
        for command in commands {
            crate::input::queue(&mut world, &mut pending, &command).unwrap();
        }
        crate::input::report_frame(&mut world, &pending);
        ui_frame_context_system(&mut world);
        acacia_window::sync_window_input_feed(&mut world);
        acacia_input::sync_world_ui_input_port(&mut world);
        acacia_ui_input::ui_input_system(&mut world);
        acacia_input::sync_world_ui_context_and_cursor(&mut world);
        acacia_window::sync_input_cursor_commands(&mut world);
        inspect(&world, true).unwrap();
        assert!(
            resolve(
                &world,
                &aliases,
                &UITestTarget::fixture("Hud", "missing"),
                UITestAction::Click
            )
            .is_err()
        );
    }
}

#[test]
fn semantic_click_refuses_disabled_hidden_and_stale_elements() {
    let (mut world, aliases) = fixture(1.0);
    let canvas = world.lookup_by_id(aliases["Hud"].value()).unwrap();
    {
        let store = world.resource_mut::<UIDocumentStore>();
        let document = store.get_mut(canvas).unwrap();
        let target = document.element_handle("choice").unwrap();
        acacia_ui_mount::set_presentation_enabled(document, target, false).unwrap();
    }
    assert!(
        resolve(
            &world,
            &aliases,
            &UITestTarget::fixture("Hud", "choice"),
            UITestAction::Click
        )
        .is_err()
    );
    {
        let store = world.resource_mut::<UIDocumentStore>();
        let document = store.get_mut(canvas).unwrap();
        let target = document.element_handle("choice").unwrap();
        acacia_ui_mount::set_presentation_enabled(document, target, true).unwrap();
        acacia_ui_mount::set_presentation_visible(document, target, false).unwrap();
    }
    assert!(
        resolve(
            &world,
            &aliases,
            &UITestTarget::fixture("Hud", "choice"),
            UITestAction::Click
        )
        .is_err()
    );
    world.despawn(canvas);
    assert!(
        resolve(
            &world,
            &aliases,
            &UITestTarget::fixture("Hud", "choice"),
            UITestAction::Click
        )
        .is_err()
    );
}

#[test]
fn scroll_action_resolves_pointer_move_and_scroll_command() {
    let (world, aliases) = fixture(1.0);
    let commands = resolve(
        &world,
        &aliases,
        &UITestTarget::fixture("Hud", "choice"),
        UITestAction::Scroll { x: 1.5, y: -3.0 },
    )
    .unwrap();
    assert_eq!(
        commands,
        vec![
            TestCommand::MovePointer {
                window: 0,
                x: 24.0,
                y: 24.0,
            },
            TestCommand::Scroll {
                window: 0,
                x: 1.5,
                y: -3.0,
            },
        ]
    );
}

#[path = "ui_windows.rs"]
mod windows;
