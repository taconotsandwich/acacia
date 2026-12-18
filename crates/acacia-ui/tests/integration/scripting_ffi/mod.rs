//! The scripting FFI's UI exports over documents authored the way a project
//! authors them: markup compiled to the bytes an import writes.

use acacia_app::FrameExecution;
use acacia_ecs::Phase;
use acacia_ecs::world::World;
use acacia_events::{
    BATCH_STATUS_INSUFFICIENT_BUFFER, DRAIN_FLAG_ALLOW_UI_PROXY, EngineEventQueue, EventBlock, FfiEngineEvent,
    FfiEngineEventBatchInfo,
};
use acacia_ffi_abi::Out;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_scripting_core::ffi::events::acacia_events_drain;
use acacia_scripting_core::ffi::world_ptr::{cross_world, enter_world};
use acacia_scripting_core::{FfiEntity, StatusCode};
use acacia_ui_api::{UIEventId, UIEventPhase};
use acacia_ui_ffi::{FfiUICanvas, acacia_ui_canvas_add};
use acacia_ui_mount::action_events::{UIActionQueueExt, decode_ui_engine_record};
use std::sync::{Arc, Mutex};

mod direct;
mod render_texture;

fn setup() -> World {
    let mut world = World::new();
    world.register_component::<acacia_ui_mount::UICanvas>("UICanvas");
    world.insert_resource(acacia_ui_mount::UIDocumentStore::new());
    world.insert_resource(EngineEventQueue::new());
    world
}

fn default_ffi_canvas() -> FfiUICanvas {
    FfiUICanvas {
        document_id: [0; 16],
        render_mode: 0,
        scale_mode: 0,
        target_window: 0,
        sort_layer: 1,
        sort_order: 0,
        target_camera: 0,
        world_placement: 0,
        reference_resolution_x: 960.0,
        reference_resolution_y: 540.0,
        screen_match_mode: 0,
        match_width_or_height: 0.5,
        pixels_per_unit: 100.0,
        world_size_x: 1.0,
        world_size_y: 1.0,
        depth_test: 1,
        face_camera: 0,
    }
}

/// The bytes an import writes for `markup`, the only shape a UI document
/// reaches a runtime in.
fn compiled_document(markup: &str) -> Vec<u8> {
    let manifest =
        acacia_ui_compiler::assemble_authoring_manifest(&[]).expect("the engine's own authoring surface merges");
    acacia_ui_compiler::compile_ui_document("tests/ui.html", markup, &manifest)
        .unwrap_or_else(|errors| panic!("test markup must compile:\n{errors}"))
        .to_bytes()
}

/// The canvas a test document is built for: an overlay on the primary
/// window, at the scale the editor's own default canvas uses.
fn canvas_build_config() -> acacia_ui_mount::systems::canvas_sync::UICanvasBuildConfig {
    acacia_ui_mount::systems::canvas_sync::UICanvasBuildConfig {
        mode: acacia_ui_mount::RenderMode::ScreenSpaceOverlay,
        scale_mode: acacia_ui_mount::CanvasScaleMode::ConstantPixelSize,
        target_window: acacia_window::PRIMARY_WINDOW_ID,
        sort_layer: 1,
        sort_order: 0,
        target_camera: None,
        world_placement: None,
        reference_resolution: [960.0, 540.0],
        screen_match_mode: acacia_ui_mount::CanvasScreenMatchMode::MatchWidthOrHeight,
        match_width_or_height: 0.5,
        pixels_per_unit: 100.0,
        world_size: [1.0, 1.0],
        depth_test: true,
        face_camera: false,
        clock: acacia_core::ClockId::REAL,
    }
}

fn mount_test_document(world: &mut World) -> (acacia_core::Entity, u32, acacia_ui_api::UIElementId) {
    let canvas = world.spawn();
    let mut data = default_ffi_canvas();
    data.document_id = [9; 16];
    assert_eq!(
        cross_world(world, || acacia_ui_canvas_add(FfiEntity::from(canvas), Some(&data))),
        StatusCode::Ok
    );

    let loader = acacia_ui_core::CompiledUIDocumentLoader;
    let mut context = LoadContext::new(acacia_core::AssetId::new());
    let bytes = compiled_document(
        r#"<!DOCTYPE html><html><body><div id="panel" acacia-id="panel"><span id="label">old</span><div command="--play"><span id="child">go</span></div></div></body></html>"#,
    );
    let document = loader.load(&bytes, &mut context).unwrap();
    let state =
        acacia_ui_mount::systems::canvas_sync::build_canvas_state_from_doc(&document, None, canvas_build_config());
    let child = state.dom().query_selector("#child").unwrap();
    let source = state.identify(child);
    world
        .resource_mut::<acacia_ui_mount::UIDocumentStore>()
        .insert(canvas, state);
    (canvas, child, source)
}

#[test]
fn canvas_add_loads_document_through_asset_server() {
    let mut world = setup();
    let mut server = acacia_loader::AssetServer::new();
    server.register_loader(acacia_ui_core::CompiledUIDocumentLoader);
    let document_id = acacia_core::AssetId::new();
    let loaded = server.load_from_bytes::<acacia_ui_core::CompiledUIDocument>(
        document_id,
        &compiled_document(r#"<!DOCTYPE html><html><body><div id="loaded">hi</div></body></html>"#),
    );
    assert!(loaded.get().is_some());
    world.insert_resource(server);
    enter_world(&mut world, |scope| {
        let canvas_entity = scope.with_mut(|world| world.spawn());
        let mut data = default_ffi_canvas();
        data.document_id = *document_id.value().as_bytes();

        let status = acacia_ui_canvas_add(FfiEntity::from(canvas_entity), Some(&data));
        assert_eq!(status, StatusCode::Ok);

        scope.with_mut(|world| {
            let canvas = world
                .get_component::<acacia_ui_mount::UICanvas>(canvas_entity)
                .expect("canvas should be added");
            assert!(
                canvas.document_id.get().is_some(),
                "managed UICanvas document handles should use the AssetServer handle"
            );
        });
    })
    .expect("no world is bound");
}

/// Read one canvas's batch through the unified FFI drain and decode its UI action events.
fn read_decoded_actions(canvas: FfiEntity, mut cursor: u64) -> (Vec<acacia_ui_api::UIActionEvent>, u64) {
    let mut out = Vec::new();
    let mut events = vec![FfiEngineEvent::default(); 64];
    let mut arena = vec![0u8; 16 * 1024];
    loop {
        let mut info = FfiEngineEventBatchInfo::default();
        // SAFETY: writable event and arena slices with matching capacities and aligned Out info.
        let status = unsafe {
            acacia_events_drain(
                EventBlock::UI_MASK,
                canvas.0,
                cursor,
                DRAIN_FLAG_ALLOW_UI_PROXY,
                events.as_mut_ptr(),
                events.len() as i32,
                arena.as_mut_ptr(),
                arena.len() as i32,
                Out::from(&mut info),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        if (info.status_flags & BATCH_STATUS_INSUFFICIENT_BUFFER) != 0 && info.read_count == 0 {
            events.resize(
                (info.total_available as usize).max(events.len() * 2),
                FfiEngineEvent::default(),
            );
            arena.resize((info.arena_written as usize).max(arena.len() * 2), 0);
            continue;
        }
        for rec in &events[..info.read_count as usize] {
            let start = rec.payload_offset as usize;
            let end = start + rec.payload_len as usize;
            let (action_rec, _local) = decode_ui_engine_record(rec, &arena[start..end]).expect("UI action decodes");
            out.push(action_rec.event);
        }
        cursor = info.next_cursor;
        if info.read_count >= info.total_available {
            break;
        }
    }
    (out, cursor)
}

#[test]
fn presentation_reads_semantic_actions_without_exposing_dom_handles() {
    let mut world = setup();
    enter_world(&mut world, |scope| {
        let (canvas, child, source) = scope.with_mut(mount_test_document);
        scope.with_mut(|world| {
            let queue = world.resource_mut::<EngineEventQueue>();
            assert!(queue.push_ui_action(
                canvas,
                acacia_ui_mount::UIActionSource {
                    node: child,
                    element: source,
                    ..Default::default()
                },
                0,
                acacia_ui_api::UIEventId::Command.at(acacia_ui_api::UIEventPhase::End),
                acacia_ui_api::UIActionModifiers::EMPTY,
                acacia_ui_api::UIActionPayload::new(acacia_ui_api::UIActionPayloadData::Command(
                    acacia_ui_api::UIActionCommand {
                        action: acacia_ui_api::UIActionId::from_name("--play"),
                        argument: acacia_ui_api::UIOptionValue::none(),
                    }
                )),
            ));
        });

        let (events, next) = read_decoded_actions(FfiEntity::from(canvas), 0);
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].what(), (UIEventId::Command, UIEventPhase::End));
        assert_eq!(
            events[0].source, source,
            "an action is addressed by element identity, never by a DOM index"
        );
        match events[0].payload.data().expect("the payload decodes") {
            acacia_ui_api::UIActionPayloadData::Command(command) => assert_eq!(
                command.action,
                acacia_ui_api::UIActionId::from_name("--play"),
                "the authored action name survives the crossing"
            ),
            other => panic!("a command carries command facts, got {other:?}"),
        }

        // The same cursor answers the same batch: reads do not drain.
        let (again, _) = read_decoded_actions(FfiEntity::from(canvas), 0);
        assert_eq!(again.len(), 1);
        let (empty, _) = read_decoded_actions(FfiEntity::from(canvas), next);
        assert!(empty.is_empty(), "resuming at the reported cursor is caught up");
    })
    .expect("no world is bound");
}

#[test]
fn presentation_action_read_reports_the_length_it_needs_before_writing() {
    let mut world = setup();
    enter_world(&mut world, |scope| {
        let (canvas, child, source) = scope.with_mut(mount_test_document);
        scope.with_mut(|world| {
            assert!(world.resource_mut::<EngineEventQueue>().push_ui_action(
                canvas,
                acacia_ui_mount::UIActionSource {
                    node: child,
                    element: source,
                    ..Default::default()
                },
                0,
                acacia_ui_api::UIEventId::Command.at(acacia_ui_api::UIEventPhase::End),
                acacia_ui_api::UIActionModifiers::EMPTY,
                acacia_ui_api::UIActionPayload::new(acacia_ui_api::UIActionPayloadData::Command(
                    acacia_ui_api::UIActionCommand {
                        action: acacia_ui_api::UIActionId::from_name("--play"),
                        argument: acacia_ui_api::UIOptionValue::none(),
                    }
                )),
            ));
        });

        let mut info = FfiEngineEventBatchInfo::default();
        let mut small = vec![0u8; 4];
        let mut slot = [FfiEngineEvent::default(); 1];
        // SAFETY: zero/short arena reports insufficient buffer without overwriting out-of-bounds.
        let status = unsafe {
            acacia_events_drain(
                EventBlock::UI_MASK,
                FfiEntity::from(canvas).0,
                0,
                DRAIN_FLAG_ALLOW_UI_PROXY,
                slot.as_mut_ptr(),
                1,
                small.as_mut_ptr(),
                small.len() as i32,
                Out::from(&mut info),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_ne!(info.status_flags & BATCH_STATUS_INSUFFICIENT_BUFFER, 0);
        assert_eq!(info.read_count, 0);
        assert!(info.arena_written > small.len() as u32);
        assert!(small.iter().all(|byte| *byte == 0), "a refused read writes nothing");
    })
    .expect("no world is bound");
}

/// Markup whose only interactive element carries an authored action name, laid
/// out at a known place so a pointer at (10, 10) lands on it.
const ACTION_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#hit { width: 40px; height: 20px; }
</style></head><body><div id="hit" command="--play"></div></body></html>"#;

/// A real app running the UI plugin's schedule, with the canvas added through
/// the same FFI entry point a C# `Start` uses.
fn action_app() -> (acacia_app::App, acacia_core::Entity) {
    let mut app = acacia_app::App::new();
    app.add_resource(acacia_window::WindowState {
        width: 200,
        height: 200,
        scale_factor: 1.0,
        ..acacia_window::WindowState::default()
    });
    app.add_plugin(acacia_input::InputPlugin);
    app.add_plugin(acacia_ui::UIPlugin);

    let document_id = acacia_core::AssetId::new();
    let document = app
        .world
        .resource_mut::<acacia_loader::AssetServer>()
        .load_from_bytes::<acacia_ui_core::CompiledUIDocument>(document_id, &compiled_document(ACTION_DOC));
    assert!(document.get().is_some(), "the test document should load");

    let canvas = app.world.spawn();
    let mut data = default_ffi_canvas();
    data.document_id = *document_id.value().as_bytes();
    enter_world(&mut app.world, |_| {
        assert_eq!(
            acacia_ui_canvas_add(FfiEntity::from(canvas), Some(&data)),
            StatusCode::Ok
        );
    })
    .expect("no world is bound");
    (app, canvas)
}

fn drive_pointer(app: &mut acacia_app::App, position: [f32; 2], buttons: &[&str]) {
    let frames = app.world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(acacia_window::PRIMARY_WINDOW_ID, position, buttons);
}

/// The managed runtime dispatches `Start`/`Update` from an exclusive `Update`
/// system that owns the world pointer for the call. Input routed in
/// `EarlyUpdate` must therefore be readable through
/// `acacia_events_drain` in the frame that produced it, not the
/// next one.
#[test]
fn presentation_actions_read_sees_this_frame_input_from_update() {
    let (mut app, canvas) = action_app();

    // `None` for a frame whose `Update` found no mounted canvas to read.
    type FrameActions = Option<Vec<(UIEventId, UIEventPhase)>>;
    let reads = Arc::new(Mutex::new(Vec::<FrameActions>::new()));
    let cursor = Arc::new(Mutex::new(0u64));
    let sink = Arc::clone(&reads);
    let cursor_sink = Arc::clone(&cursor);
    app.add_exclusive_system(Phase::Update, move |world: &mut World| {
        let canvas = FfiEntity::from(canvas);
        if world
            .resource::<acacia_ui_mount::UIDocumentStore>()
            .get(acacia_core::Entity::from(canvas))
            .is_none()
        {
            sink.lock().unwrap().push(None);
            return;
        }
        acacia_scripting_core::ffi::world_ptr::enter_world(world, |_| {
            // A managed consumer keeps its own cursor and resumes from it, which is
            // what makes the read non-draining across frames.
            let mut cursor = cursor_sink.lock().unwrap();
            let (events, next) = read_decoded_actions(canvas, *cursor);
            *cursor = next;
            sink.lock()
                .unwrap()
                .push(Some(events.iter().map(|event| event.what()).collect()));
        })
        .expect("the scripting runtime owns the world pointer during Update");
    });

    // Frame one mounts and lays the canvas out, frame two presses on the action
    // element, and frame three releases it into a click.
    app.run_frame(FrameExecution::UpdateOnly);
    drive_pointer(&mut app, [10.0, 10.0], &["LeftButton"]);
    app.run_frame(FrameExecution::UpdateOnly);
    drive_pointer(&mut app, [10.0, 10.0], &[]);
    app.run_frame(FrameExecution::UpdateOnly);

    let reads = reads.lock().unwrap();
    let kinds = |frame: &FrameActions| frame.as_ref().expect("the canvas should be mounted").clone();
    assert_eq!(reads.len(), 3, "one managed read per frame");
    assert!(
        reads[0].is_none(),
        "the canvas only mounts in the LateUpdate pass of its first frame"
    );
    assert_eq!(
        kinds(&reads[1]),
        vec![
            (UIEventId::Mount, UIEventPhase::Start),
            // `pointerenter` on html, body and the action element.
            (UIEventId::Hover, UIEventPhase::Start),
            (UIEventId::Hover, UIEventPhase::Start),
            (UIEventId::Hover, UIEventPhase::Start),
            (UIEventId::Hover, UIEventPhase::Update),
            (UIEventId::Press, UIEventPhase::Start),
        ],
        "the press must reach a managed Update in its own frame, behind the \
         mount the previous frame published after Update"
    );
    assert_eq!(
        kinds(&reads[2]),
        vec![
            (UIEventId::Press, UIEventPhase::End),
            (UIEventId::Click, UIEventPhase::End),
            (UIEventId::Command, UIEventPhase::End),
        ],
        "the click must reach a managed Update in its own frame, with no \
         actions carried over from the press frame"
    );
    let play = acacia_ui_api::UIActionId::from_name("--play");
    drop(reads);
    enter_world(&mut app.world, |_| {
        let (events, _) = read_decoded_actions(FfiEntity::from(canvas), 0);
        assert!(
            events
                .iter()
                .filter(|event| event.what() == (UIEventId::Command, UIEventPhase::End))
                .all(|event| matches!(
                    event.payload.data(),
                    Ok(acacia_ui_api::UIActionPayloadData::Command(command)) if command.action == play
                )),
            "actions stay addressed by authored name, never by DOM index"
        );
    })
    .expect("no world is bound");
}
