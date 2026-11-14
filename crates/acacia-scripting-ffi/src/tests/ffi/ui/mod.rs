use super::*;
use acacia_app::FrameExecution;
use acacia_ecs::Phase;
use acacia_ecs::world::World;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::ffi::world_ptr::{cross_world, enter_world};
use acacia_ui::{UiEventId, UiEventPhase};
use std::sync::{Arc, Mutex};

mod direct;
mod mount;
mod text_renderer;

fn setup() -> World {
    let mut world = World::new();
    world.register_component::<acacia_ui::UICanvas>("UICanvas");
    world.insert_resource(acacia_ui::UiDocumentStore::new());
    world.insert_resource(acacia_ui::UiActionStream::new());
    world
}

fn default_ffi_canvas() -> FfiUiCanvas {
    FfiUiCanvas {
        document_id: [0; 16],
        render_mode: 0,
        scale_mode: 0,
        target_window: 0,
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
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[])
        .expect("the engine's own authoring surface merges");
    acacia_ui_compiler::compile_ui_document("tests/ui.html", markup, &manifest)
        .unwrap_or_else(|errors| panic!("test markup must compile:\n{errors}"))
        .to_bytes()
}

/// The canvas a test document is built for: an overlay on the primary
/// window, at the scale the editor's own default canvas uses.
fn canvas_build_config() -> acacia_ui::systems::UICanvasBuildConfig {
    acacia_ui::systems::UICanvasBuildConfig {
        mode: acacia_ui::RenderMode::ScreenSpaceOverlay,
        scale_mode: acacia_ui::CanvasScaleMode::ConstantPixelSize,
        target_window: acacia_window::PRIMARY_WINDOW_ID,
        sort_order: 0,
        target_camera: None,
        world_placement: None,
        reference_resolution: [960.0, 540.0],
        screen_match_mode: acacia_ui::CanvasScreenMatchMode::MatchWidthOrHeight,
        match_width_or_height: 0.5,
        pixels_per_unit: 100.0,
        world_size: [1.0, 1.0],
        depth_test: true,
        face_camera: false,
    }
}

/// What the FFI reports for the canvas on `entity`.
fn canvas_of(entity: FfiEntity) -> Result<FfiUiCanvas, StatusCode> {
    let mut out = FfiUiCanvas {
        target_camera: u64::MAX,
        ..default_ffi_canvas()
    };
    match acacia_ui_canvas_get(entity, Out::from(&mut out)) {
        StatusCode::Ok => Ok(out),
        status => Err(status),
    }
}

fn mount_test_document(world: &mut World) -> (acacia_core::Entity, u32, acacia_ui::UiElementId) {
    let canvas = world.spawn();
    let mut data = default_ffi_canvas();
    data.document_id = [9; 16];
    assert_eq!(
        cross_world(world, || acacia_ui_canvas_add(
            FfiEntity::from(canvas),
            Some(&data)
        )),
        StatusCode::Ok
    );

    let loader = acacia_ui::CompiledUiDocumentLoader;
    let mut context = LoadContext::new(acacia_core::AssetId::new());
    let bytes = compiled_document(
        r#"<html><body><div id="panel" data-acacia-id="panel"><span id="label">old</span><div data-action="play"><span id="child">go</span></div></div></body></html>"#,
    );
    let document = loader.load(&bytes, &mut context).unwrap();
    let state =
        acacia_ui::systems::build_canvas_state_from_doc(&document, None, canvas_build_config());
    let child = state.dom().query_selector("#child").unwrap();
    let source = state.identify(child);
    world
        .resource_mut::<acacia_ui::UiDocumentStore>()
        .insert(canvas, state);
    (canvas, child, source)
}

#[test]
fn canvas_get_no_world() {
    assert_eq!(
        canvas_of(FfiEntity(1)).err(),
        Some(StatusCode::InternalError)
    );
}

#[test]
fn canvas_get_null_ptr() {
    let mut world = setup();
    enter_world(&mut world, |_| {
        let status = acacia_ui_canvas_get(FfiEntity(1), Out::null());
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(
            acacia_scripting_core::error_buffer::peek_last_error(),
            "out_data: null pointer"
        );
        assert_eq!(
            acacia_ui_canvas_set(FfiEntity(1), None),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_scripting_core::error_buffer::peek_last_error(),
            "data: null pointer"
        );
    })
    .expect("no world is bound");
}

#[test]
#[cfg(feature = "acacia-rendering3d")]
fn canvas_add_get_set_round_trips_target_camera() {
    let mut world = setup();
    world.register_component::<acacia_render3d::Camera3D>("Camera3D");
    // A canvas target camera is only valid once a render backend has registered
    // its target validator, the way `acacia_render3d`'s plugin does at startup.
    let mut camera_providers = acacia_render::CameraViewportProviders::new();
    camera_providers.register_target_validator(acacia_render3d::is_camera3d_target);
    world.insert_resource(camera_providers);
    enter_world(&mut world, |scope| {
        let canvas_entity = scope.with_mut(|world| world.spawn());
        let camera_entity = scope.with_mut(|world| world.spawn());
        scope.with_mut(|world| {
            world.add_component(camera_entity, acacia_render3d::Camera3D::default())
        });

        let mut data = default_ffi_canvas();
        data.document_id = [3; 16];
        data.render_mode = render_mode_to_u8(acacia_ui::RenderMode::ScreenSpaceCamera);
        data.sort_order = 7;
        data.target_camera = FfiEntity::from(camera_entity).0;

        let status = acacia_ui_canvas_add(FfiEntity::from(canvas_entity), Some(&data));
        assert_eq!(status, StatusCode::Ok);

        let out = canvas_of(FfiEntity::from(canvas_entity)).expect("the canvas reads back");
        assert_eq!(out.target_camera, FfiEntity::from(camera_entity).0);
        assert_eq!(out.sort_order, 7);

        data.target_camera = 0;
        let status = acacia_ui_canvas_set(FfiEntity::from(canvas_entity), Some(&data));
        assert_eq!(status, StatusCode::InvalidArgument);

        data.render_mode = render_mode_to_u8(acacia_ui::RenderMode::ScreenSpaceOverlay);
        let status = acacia_ui_canvas_set(FfiEntity::from(canvas_entity), Some(&data));
        assert_eq!(status, StatusCode::Ok);

        let out = canvas_of(FfiEntity::from(canvas_entity)).expect("the canvas reads back");
        assert_eq!(out.target_camera, 0);
    })
    .expect("no world is bound");
}

#[test]
fn canvas_add_rejects_screen_space_camera_without_target_camera() {
    let mut world = setup();
    enter_world(&mut world, |scope| {
        let canvas_entity = scope.with_mut(|world| world.spawn());
        let mut data = default_ffi_canvas();
        data.document_id = [4; 16];
        data.render_mode = render_mode_to_u8(acacia_ui::RenderMode::ScreenSpaceCamera);

        let status = acacia_ui_canvas_add(FfiEntity::from(canvas_entity), Some(&data));
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn canvas_add_rejects_world_space_without_world_placement() {
    let mut world = setup();
    enter_world(&mut world, |scope| {
        let canvas_entity = scope.with_mut(|world| world.spawn());
        let mut data = default_ffi_canvas();
        data.document_id = [5; 16];
        data.render_mode = render_mode_to_u8(acacia_ui::RenderMode::WorldSpace);

        let status = acacia_ui_canvas_add(FfiEntity::from(canvas_entity), Some(&data));
        assert_eq!(status, StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

#[test]
fn canvas_add_loads_document_through_asset_server() {
    let mut world = setup();
    let mut server = acacia_loader::AssetServer::new();
    server.register_loader(acacia_ui::CompiledUiDocumentLoader);
    let document_id = acacia_core::AssetId::new();
    let loaded = server.load_from_bytes::<acacia_ui::CompiledUiDocument>(
        document_id,
        &compiled_document(r#"<html><body><div id="loaded">hi</div></body></html>"#),
    );
    assert!(loaded.get().is_some());
    world.insert_resource(server);
    enter_world(&mut world, |scope| {
        let canvas_entity = scope.with_mut(|world| world.spawn());
        let mut data = default_ffi_canvas();
        data.document_id = *document_id.uuid().as_bytes();

        let status = acacia_ui_canvas_add(FfiEntity::from(canvas_entity), Some(&data));
        assert_eq!(status, StatusCode::Ok);

        scope.with_mut(|world| {
            let canvas = world
                .get_component::<acacia_ui::UICanvas>(canvas_entity)
                .expect("canvas should be added");
            assert!(
                canvas.document.get().is_some(),
                "managed UICanvas document handles should use the AssetServer handle"
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn canvas_remove_no_component() {
    let mut world = setup();
    enter_world(&mut world, |scope| {
        let e = scope.with_mut(|world| world.spawn());
        let ffi_e = FfiEntity::from(e);
        let status = acacia_ui_canvas_remove(ffi_e);
        assert_eq!(status, StatusCode::ComponentNotFound);
    })
    .expect("no world is bound");
}

/// Read one canvas's batch through the FFI exactly the way a managed caller
/// does: probe for the size, allocate it, then read.
fn read_action_message(canvas: FfiEntity, cursor: u64) -> Vec<u8> {
    // SAFETY: a zero capacity never touches the buffer.
    let required =
        unsafe { acacia_ui_presentation_actions_read(canvas, cursor, core::ptr::null_mut(), 0) };
    assert!(
        required < -1,
        "an empty buffer must report the length it needs, got {required}: {}",
        acacia_scripting_core::error_buffer::peek_last_error()
    );
    let mut buffer = vec![0u8; (-required) as usize];
    // SAFETY: `buffer` is writable for its whole length.
    let written = unsafe {
        acacia_ui_presentation_actions_read(
            canvas,
            cursor,
            buffer.as_mut_ptr(),
            buffer.len() as i32,
        )
    };
    assert_eq!(written, -required, "the reported length is the written one");
    buffer
}

#[test]
fn presentation_actions_read_names_a_bad_output_buffer() {
    for (capacity, error) in [
        (-1, "out_message: negative length -1"),
        (4, "out_message: null pointer with length 4"),
    ] {
        // SAFETY: a null buffer with a nonzero capacity is refused before it
        // is touched.
        let read = unsafe {
            acacia_ui_presentation_actions_read(FfiEntity(1), 0, core::ptr::null_mut(), capacity)
        };
        assert_eq!(read, -1);
        assert_eq!(
            acacia_scripting_core::error_buffer::peek_last_error(),
            error
        );
    }
}

/// The events one batch message carries, with the cursor to resume from.
fn decode_actions(bytes: &[u8]) -> (Vec<acacia_ui::UiActionEvent>, u64) {
    let message = acacia_ui::UiMessage::parse(bytes).expect("the FFI writes a valid message");
    let batch = message
        .root::<acacia_ui::UiActionBatch>()
        .expect("the root is an action batch");
    assert!(
        !batch.error.is_present(),
        "an in-window read reports no error"
    );
    (
        message.list(batch.events).expect("the events decode"),
        batch.next_cursor.get(),
    )
}

#[test]
fn presentation_reads_semantic_actions_without_exposing_dom_handles() {
    let mut world = setup();
    enter_world(&mut world, |scope| {
        let (canvas, child, source) = scope.with_mut(mount_test_document);
        scope.with_mut(|world| {
            let stream = world.resource_mut::<acacia_ui::UiActionStream>();
            assert!(stream.push(
                canvas,
                acacia_ui::UiActionSource {
                    node: child,
                    element: source,
                    ..Default::default()
                },
                0,
                acacia_ui::UiEventId::Command.at(acacia_ui::UiEventPhase::End),
                acacia_ui::UiActionModifiers::EMPTY,
                acacia_ui::UiActionPayload::new(acacia_ui::UiActionPayloadData::Command(
                    acacia_ui::UiActionCommand {
                        action: acacia_ui::UiActionId::from_name("play"),
                        argument: acacia_ui::UiOptionValue::none(),
                    }
                )),
            ));
        });

        let (events, next) = decode_actions(&read_action_message(FfiEntity::from(canvas), 0));
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].what(), (UiEventId::Command, UiEventPhase::End));
        assert_eq!(
            events[0].source, source,
            "an action is addressed by element identity, never by a DOM index"
        );
        match events[0].payload.data().expect("the payload decodes") {
            acacia_ui::UiActionPayloadData::Command(command) => assert_eq!(
                command.action,
                acacia_ui::UiActionId::from_name("play"),
                "the authored action name survives the crossing"
            ),
            other => panic!("a command carries command facts, got {other:?}"),
        }

        // The same cursor answers the same batch: reads do not drain.
        let (again, _) = decode_actions(&read_action_message(FfiEntity::from(canvas), 0));
        assert_eq!(again.len(), 1);
        let (empty, _) = decode_actions(&read_action_message(FfiEntity::from(canvas), next));
        assert!(
            empty.is_empty(),
            "resuming at the reported cursor is caught up"
        );
    })
    .expect("no world is bound");
}

#[test]
fn presentation_action_read_reports_the_length_it_needs_before_writing() {
    let mut world = setup();
    enter_world(&mut world, |scope| {
        let (canvas, child, source) = scope.with_mut(mount_test_document);
        scope.with_mut(|world| {
            assert!(world.resource_mut::<acacia_ui::UiActionStream>().push(
                canvas,
                acacia_ui::UiActionSource {
                    node: child,
                    element: source,
                    ..Default::default()
                },
                0,
                acacia_ui::UiEventId::Command.at(acacia_ui::UiEventPhase::End),
                acacia_ui::UiActionModifiers::EMPTY,
                acacia_ui::UiActionPayload::new(acacia_ui::UiActionPayloadData::Command(
                    acacia_ui::UiActionCommand {
                        action: acacia_ui::UiActionId::from_name("play"),
                        argument: acacia_ui::UiOptionValue::none(),
                    }
                )),
            ));
        });

        // SAFETY: a zero capacity never touches the buffer.
        let required = unsafe {
            acacia_ui_presentation_actions_read(
                FfiEntity::from(canvas),
                0,
                core::ptr::null_mut(),
                0,
            )
        };
        assert!(required < -1);
        let mut small = vec![0u8; (-required) as usize - 1];
        // SAFETY: `small` is writable for its whole length.
        let refused = unsafe {
            acacia_ui_presentation_actions_read(
                FfiEntity::from(canvas),
                0,
                small.as_mut_ptr(),
                small.len() as i32,
            )
        };
        assert_eq!(
            refused, required,
            "a buffer one byte short is refused with the length it needs"
        );
        assert!(
            small.iter().all(|byte| *byte == 0),
            "a refused read writes nothing"
        );
    })
    .expect("no world is bound");
}

/// Markup whose only interactive element carries an authored action name, laid
/// out at a known place so a pointer at (10, 10) lands on it.
const ACTION_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#hit { width: 40px; height: 20px; }
</style></head><body><div id="hit" data-action="play"></div></body></html>"#;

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
    app.add_resource(acacia_input::InputResource::new());
    app.add_plugin(acacia_ui::UiPlugin);

    let document_id = acacia_core::AssetId::new();
    let document = app
        .world
        .resource_mut::<acacia_loader::AssetServer>()
        .load_from_bytes::<acacia_ui::CompiledUiDocument>(
        document_id,
        &compiled_document(ACTION_DOC),
    );
    assert!(document.get().is_some(), "the test document should load");

    let canvas = app.world.spawn();
    let mut data = default_ffi_canvas();
    data.document_id = *document_id.uuid().as_bytes();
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
/// `acacia_ui_presentation_actions_read` in the frame that produced it, not the
/// next one.
#[test]
fn presentation_actions_read_sees_this_frame_input_from_update() {
    let (mut app, canvas) = action_app();

    // `None` for a frame whose `Update` found no mounted canvas to read.
    let reads: Arc<Mutex<Vec<Option<Vec<(UiEventId, UiEventPhase)>>>>> =
        Arc::new(Mutex::new(Vec::new()));
    let cursor = Arc::new(Mutex::new(0u64));
    let sink = Arc::clone(&reads);
    let cursor_sink = Arc::clone(&cursor);
    app.add_exclusive_system(Phase::Update, move |world: &mut World| {
        let canvas = FfiEntity::from(canvas);
        if world
            .resource::<acacia_ui::UiDocumentStore>()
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
            let (events, next) = decode_actions(&read_action_message(canvas, *cursor));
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
    let kinds = |frame: &Option<Vec<(UiEventId, UiEventPhase)>>| {
        frame
            .as_ref()
            .expect("the canvas should be mounted")
            .clone()
    };
    assert_eq!(reads.len(), 3, "one managed read per frame");
    assert!(
        reads[0].is_none(),
        "the canvas only mounts in the LateUpdate pass of its first frame"
    );
    assert_eq!(
        kinds(&reads[1]),
        vec![
            (UiEventId::Mount, UiEventPhase::Start),
            (UiEventId::Hover, UiEventPhase::Start),
            (UiEventId::Hover, UiEventPhase::Update),
            (UiEventId::Press, UiEventPhase::Start),
        ],
        "the press must reach a managed Update in its own frame, behind the \
         mount the previous frame published after Update"
    );
    assert_eq!(
        kinds(&reads[2]),
        vec![
            (UiEventId::Press, UiEventPhase::End),
            (UiEventId::Click, UiEventPhase::End),
            (UiEventId::Command, UiEventPhase::End),
        ],
        "the click must reach a managed Update in its own frame, with no \
         actions carried over from the press frame"
    );
    let play = acacia_ui::UiActionId::from_name("play");
    drop(reads);
    enter_world(&mut app.world, |_| {
        let (events, _) = decode_actions(&read_action_message(FfiEntity::from(canvas), 0));
        assert!(
            events
                .iter()
                .filter(|event| event.what() == (UiEventId::Command, UiEventPhase::End))
                .all(|event| matches!(
                    event.payload.data(),
                    Ok(acacia_ui::UiActionPayloadData::Command(command)) if command.action == play
                )),
            "actions stay addressed by authored name, never by DOM index"
        );
    })
    .expect("no world is bound");
}
