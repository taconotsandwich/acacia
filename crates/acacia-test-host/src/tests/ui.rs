use super::*;
use acacia_app::{SortLayer, SortOrder};
use acacia_ecs::World;
use acacia_ui_mount::{UIDocumentStore, systems::*};
use acacia_window::{PRIMARY_WINDOW_ID, WindowInputFrames, WindowState};

const CHOICE_MARKUP: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
input { position: absolute; margin: 0; left: 8px; top: 8px; width: 32px; height: 32px; }
</style></head><body><input id="choice" type="checkbox"></body></html>"#;

fn fixture(scale_factor: f64) -> (World, BTreeMap<String, NodeId>) {
    fixture_markup(scale_factor, CHOICE_MARKUP)
}

fn mount_canvas_in(world: &mut World, markup: &str) -> acacia_core::Entity {
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[]).unwrap();
    let document = acacia_ui_compiler::compile_ui_document("test.html", markup, &manifest).unwrap();
    let canvas = world.spawn();
    let mounted = build_canvas_state_from_doc(
        world,
        canvas,
        &document,
        None,
        UICanvasBuildConfig {
            mode: acacia_ui_mount::RenderMode::ScreenSpaceOverlay,
            scale_mode: acacia_ui_mount::CanvasScaleMode::ConstantPixelSize,
            target_window: PRIMARY_WINDOW_ID,
            sort_layer: SortLayer::new(1),
            sort_order: SortOrder::new(0),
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
    world.resource_mut::<UIDocumentStore>().insert(canvas, mounted);
    canvas
}

fn fixture_markup(scale_factor: f64, markup: &str) -> (World, BTreeMap<String, NodeId>) {
    let mut world = World::new();
    world.insert_resource(WindowState {
        width: 200,
        height: 200,
        scale_factor,
        ..Default::default()
    });
    world.insert_resource(acacia_window::WindowCommands::default());
    world.insert_resource(WindowInputFrames::default());
    world.insert_resource(acacia_input::engine::input_new());
    world.insert_resource(acacia_events::EngineEventQueue::new());
    world.insert_resource(UIDocumentStore::new());
    world.insert_resource(acacia_text::FontSystem::new());
    let canvas = mount_canvas_in(&mut world, markup);
    let node = NodeId::new(world.assign_id(canvas));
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
        assert_eq!(
            acacia_test::engine::failure_expected(&failure),
            Some(&serde_json::json!(true))
        );
        assert_eq!(
            acacia_test::engine::failure_actual(&failure),
            Some(&serde_json::json!(false))
        );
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
        acacia_ui_input::ui_input_system(&mut world);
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
    UIDocumentStore::with_instance_mut(&mut world, canvas, |world, document| {
        let target = document.element_handle(world, "choice").unwrap();
        acacia_ui_mount::set_presentation_enabled(world, document, target, false).unwrap();
    })
    .unwrap();
    assert!(
        resolve(
            &world,
            &aliases,
            &UITestTarget::fixture("Hud", "choice"),
            UITestAction::Click
        )
        .is_err()
    );
    UIDocumentStore::with_instance_mut(&mut world, canvas, |world, document| {
        let target = document.element_handle(world, "choice").unwrap();
        acacia_ui_mount::set_presentation_enabled(world, document, target, true).unwrap();
        acacia_ui_mount::set_presentation_hidden(world, document, target, true).unwrap();
    })
    .unwrap();
    acacia_ui_mount::systems::style::ui_style_resolution_system(&mut world);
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

#[test]
fn expect_visible_honours_hidden_ancestors_display_none_and_visibility_hidden() {
    let (mut world, aliases) = fixture_markup(
        1.0,
        r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 200px; height: 200px; }
button { width: 40px; height: 20px; }
#disp-none { display: none; }
#disp-parent { display: none; }
#vis-hidden { visibility: hidden; }
#vis-parent { visibility: hidden; }
#vis-override { visibility: visible; }
</style></head><body>
<div id="gate-parent"><button id="gate-child">Gate</button></div>
<button id="disp-none">None</button>
<div id="disp-parent"><button id="disp-child">Child</button></div>
<button id="vis-hidden">Hidden</button>
<div id="vis-parent">
  <button id="vis-inherited">Inherited</button>
  <button id="vis-override">Shown</button>
</div>
</body></html>"#,
    );
    let expect_vis = |world: &World, id: &str, value: bool| {
        resolve(
            world,
            &aliases,
            &UITestTarget::fixture("Hud", id),
            UITestAction::ExpectVisible { value },
        )
    };

    // Initially visible child under gate-parent.
    expect_vis(&world, "gate-child", true).unwrap();
    // Self and ancestor `display: none`.
    expect_vis(&world, "disp-none", false).unwrap();
    assert!(expect_vis(&world, "disp-none", true).is_err());
    expect_vis(&world, "disp-child", false).unwrap();
    assert!(
        resolve(
            &world,
            &aliases,
            &UITestTarget::fixture("Hud", "disp-child"),
            UITestAction::Click
        )
        .is_err()
    );
    // `visibility: hidden` (self and inherited) vs descendant `visibility: visible`.
    expect_vis(&world, "vis-hidden", false).unwrap();
    expect_vis(&world, "vis-inherited", false).unwrap();
    expect_vis(&world, "vis-override", true).unwrap();
    assert!(
        resolve(
            &world,
            &aliases,
            &UITestTarget::fixture("Hud", "vis-hidden"),
            UITestAction::Click
        )
        .is_err()
    );

    // Hide the ancestor via the HTML `hidden` attribute: the child's own
    // `hidden` stays `false` (`presentation_hidden`), while `ExpectVisible`
    // reports `false` once styles resolve.
    let canvas = world.lookup_by_id(aliases["Hud"].value()).unwrap();
    UIDocumentStore::with_instance_mut(&mut world, canvas, |world, document| {
        let parent = document.element_handle(world, "gate-parent").unwrap();
        let child = document.element_handle(world, "gate-child").unwrap();
        acacia_ui_mount::set_presentation_hidden(world, document, parent, true).unwrap();
        assert_eq!(acacia_ui_mount::presentation_hidden(world, document, child), Ok(false));
    })
    .unwrap();
    acacia_ui_mount::systems::style::ui_style_resolution_system(&mut world);
    expect_vis(&world, "gate-child", false).unwrap();
    assert!(expect_vis(&world, "gate-child", true).is_err());
    assert!(
        resolve(
            &world,
            &aliases,
            &UITestTarget::fixture("Hud", "gate-child"),
            UITestAction::Click
        )
        .is_err()
    );

    // Still false after style resolution runs.
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);
    expect_vis(&world, "gate-child", false).unwrap();
}

#[path = "ui_windows.rs"]
mod windows;
