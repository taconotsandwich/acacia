// -----------------------------------------------------------------------
// A world holding mounted canvases, and the passes of the frame a script is
// scheduled in. Input and paint are left out: a test writes what a script
// would write, runs the passes in their scheduled order, and reads the
// snapshot back.
// -----------------------------------------------------------------------

/// One canvas mounting `html` on the primary window, in a world wired the
/// way the plugin wires one, with one frame already run so layout has
/// settled.
fn world(html: &str) -> (World, Entity) {
    let mut world = World::new();
    world.insert_resource(WindowState {
        width: 200,
        height: 200,
        scale_factor: 1.0,
        ..WindowState::default()
    });
    world.insert_resource(acacia_ui_mount::systems::UIFrameContext::default());
    world.insert_resource(UIDocumentStore::new());
    world.insert_resource(EngineEventQueue::new());
    world.insert_resource(UIPresentationCommands::new());
    world.insert_resource(UIPresentationSnapshot::new());
    world.insert_resource(UIScriptActionCursor::new());
    world.insert_resource(UIScriptCommandResults::default());
    world.register_event::<UIActionEvent>();
    let canvas = add_canvas(&mut world, html, PRIMARY_WINDOW_ID, 0);
    frame(&mut world);
    (world, canvas)
}

/// Mount `html` on another canvas of `window`, drawn above the canvases with
/// a lower `sort_order`.
fn add_canvas(world: &mut World, html: &str, window: WindowId, sort_order: i16) -> Entity {
    let document = acacia_ui_mount::test_support::document(html);
    let state = build_canvas_state_from_doc(
        &document,
        None,
        UICanvasBuildConfig {
            mode: RenderMode::ScreenSpaceOverlay,
            scale_mode: CanvasScaleMode::ConstantPixelSize,
            target_window: window,
            sort_layer: 1,
            sort_order,
            target_camera: None,
            world_placement: None,
            reference_resolution: [200.0, 200.0],
            screen_match_mode: CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 100.0,
            world_size: [1.0, 1.0],
            depth_test: true,
            face_camera: false,
            clock: acacia_core::ClockId::REAL,
        },
    );
    let canvas = world.spawn();
    world.resource_mut::<UIDocumentStore>().insert(canvas, state);
    canvas
}

/// Run one frame in the order the plugin schedules it, without input and
/// paint. The point a script's `Update` writes into the queue is between the
/// pass that publishes actions and the pass that takes the queue.
fn frame(world: &mut World) {
    world.swap_events();
    world.resource_mut::<EngineEventQueue>().begin_frame();
    acacia_ui_mount::systems::ui_selection_actions_flush_system(world);
    acacia_ui_mount::systems::ui_frame_context_system(world);
    ui_script_action_publish_system(world);
    ui_script_command_system(world);
    acacia_ui_mount::systems::popup::ui_popup_state_system(world);
    acacia_ui_mount::systems::style::ui_style_resolution_system(world);
    acacia_ui_mount::systems::layout::ui_layout_system(world);
    acacia_ui_mount::systems::popup::ui_popup_placement_system(world);
    acacia_ui_mount::systems::semantics::ui_semantics_system(world);
    ui_script_snapshot_system(world);
}

/// Write into the command queue the way a script's `Update` writes into it.
fn queue<T>(world: &mut World, write: impl FnOnce(&mut UIPresentationCommands) -> T) -> T {
    write(world.resource_mut::<UIPresentationCommands>())
}

/// The identity of the element an authored id names on `canvas`.
fn element(world: &World, canvas: Entity, authored_id: &str) -> UIElementId {
    world
        .resource::<UIDocumentStore>()
        .get(canvas)
        .expect("the canvas is mounted")
        .element_handle(authored_id)
        .expect("the test document authors this id")
}

/// The document instance `canvas` mounts.
fn instance(world: &World, canvas: Entity) -> UIDocumentInstanceId {
    world
        .resource::<UIDocumentStore>()
        .get(canvas)
        .expect("the canvas is mounted")
        .document_instance()
}

/// The snapshot the last frame published.
fn snapshot(world: &World) -> acacia_ecs::Borrow<'_, UIPresentationSnapshot> {
    world.resource::<UIPresentationSnapshot>()
}

/// What the last frame published for one command.
fn outcome(world: &World, command: UICommandId) -> Result<UICommandResultValueData, UICommandError> {
    let published = snapshot(world);
    let result = published
        .result(command)
        .unwrap_or_else(|| panic!("every queued command is answered; {command:?} was not"));
    match result.error.get() {
        Some(error) => Err(error),
        None => Ok(result.value.data().expect("a published result decodes")),
    }
}

/// The value one served command produced.
fn served(world: &World, command: UICommandId) -> UICommandResultValueData {
    outcome(world, command).unwrap_or_else(|error| panic!("{command:?} was refused: {error:?}"))
}

/// Why one command was refused.
fn refused(world: &World, command: UICommandId) -> UICommandError {
    match outcome(world, command) {
        Err(error) => error,
        Ok(value) => panic!("{command:?} was served: {value:?}"),
    }
}

/// The text a served read carries, out of the snapshot's own arena.
fn served_text(world: &World, command: UICommandId) -> String {
    let text = match served(world, command) {
        UICommandResultValueData::Property(value) => match value.data() {
            Ok(UIPropertyValueData::String(text)) => text,
            other => panic!("expected a string, got {other:?}"),
        },
        UICommandResultValueData::Value(value) => match value.data() {
            Ok(UIValueData::Text(text)) => text,
            other => panic!("expected text, got {other:?}"),
        },
        other => panic!("expected text, got {other:?}"),
    };
    arena_str(snapshot(world).arena(), text)
        .expect("published text names the snapshot's own arena")
        .to_owned()
}
