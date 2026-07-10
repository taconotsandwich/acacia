use super::*;
use acacia_ecs::world::World;
use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

fn setup() -> World {
    clear_world_ptr();
    let mut world = World::new();
    world.register_component::<acacia_ui::UICanvas>("UICanvas");
    world.insert_resource(acacia_ui::UiDocumentStore::new());
    world.insert_resource(acacia_ui::UiEventQueue::new());
    world
}

fn setup_with_canvas(world: &mut World) -> (FfiEntity, acacia_core::Entity) {
    let e = world.spawn();
    let ffi_e = FfiEntity::from(e);

    let canvas = acacia_ui::UICanvas {
        document: acacia_loader::Handle::new(acacia_core::AssetId::from_uuid(
            uuid::Uuid::from_bytes([0u8; 16]),
        )),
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
    };
    world.insert(e, canvas);

    let mut state = acacia_ui::UICanvasState {
        dom: acacia_ui::DomTree::new(),
        layout_tree: acacia_ui_layout::LayoutTree::new(),
        paint_list: acacia_ui_paint::PaintList::new(),
        shaped_text: std::collections::HashMap::new(),
        shaped_text_keys: std::collections::HashMap::new(),
        shaped_text_atlas_keys: std::collections::HashMap::new(),
        measure_cache: std::collections::HashMap::new(),
        stylesheets: Vec::new(),
        pending_css_keys: Vec::new(),
        css_handles: Vec::new(),
        needs_full_rebuild: false,
        last_layout_size: None,
        render_mode: acacia_ui::RenderMode::ScreenSpaceOverlay,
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
        transitions: std::collections::HashMap::new(),
        geometry_cache: acacia_ui::geometry_cache::GeometryCache::new(),
        hovered_node: None,
        pressed_node: None,
        focused_node: None,
        caret: 0,
        compositor_opacity: std::collections::HashMap::new(),
    };
    let div_idx = state.dom.add_node(0, "div");
    state.dom.node_mut(div_idx).text_content = Some("Hello".to_owned());
    state
        .dom
        .node_mut(div_idx)
        .classes
        .push("active".to_owned());
    state.dom.node_mut(div_idx).id = Some("main".to_owned());

    let store = world
        .get_resource_mut::<acacia_ui::UiDocumentStore>()
        .unwrap();
    store.insert(e, state);

    (ffi_e, e)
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

#[test]
fn canvas_get_no_world() {
    clear_world_ptr();
    let mut out = default_ffi_canvas();
    let status = unsafe { acacia_ui_canvas_get(FfiEntity(1), &mut out) };
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn canvas_get_null_ptr() {
    let mut world = setup();
    set_world_ptr(&mut world as *mut World);

    let status = unsafe { acacia_ui_canvas_get(FfiEntity(1), std::ptr::null_mut()) };
    assert_eq!(status, StatusCode::InvalidArgument);

    clear_world_ptr();
}

#[test]
fn canvas_add_get_set_round_trips_target_camera() {
    let mut world = setup();
    world.register_component::<acacia_render::Camera3D>("Camera3D");
    set_world_ptr(&mut world as *mut World);

    let canvas_entity = world.spawn();
    let camera_entity = world.spawn();
    world.add_component(camera_entity, acacia_render::Camera3D::default());

    let mut data = default_ffi_canvas();
    data.document_id = [3; 16];
    data.render_mode = render_mode_to_u8(acacia_ui::RenderMode::ScreenSpaceCamera);
    data.sort_order = 7;
    data.target_camera = FfiEntity::from(camera_entity).0;

    let status = unsafe { acacia_ui_canvas_add(FfiEntity::from(canvas_entity), &data) };
    assert_eq!(status, StatusCode::Ok);

    let mut out = default_ffi_canvas();
    let status = unsafe { acacia_ui_canvas_get(FfiEntity::from(canvas_entity), &mut out) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(out.target_camera, FfiEntity::from(camera_entity).0);
    assert_eq!(out.sort_order, 7);

    data.target_camera = 0;
    let status = unsafe { acacia_ui_canvas_set(FfiEntity::from(canvas_entity), &data) };
    assert_eq!(status, StatusCode::InvalidArgument);

    data.render_mode = render_mode_to_u8(acacia_ui::RenderMode::ScreenSpaceOverlay);
    let status = unsafe { acacia_ui_canvas_set(FfiEntity::from(canvas_entity), &data) };
    assert_eq!(status, StatusCode::Ok);

    let status = unsafe { acacia_ui_canvas_get(FfiEntity::from(canvas_entity), &mut out) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(out.target_camera, 0);

    clear_world_ptr();
}

#[test]
fn canvas_add_rejects_screen_space_camera_without_target_camera() {
    let mut world = setup();
    set_world_ptr(&mut world as *mut World);

    let canvas_entity = world.spawn();
    let mut data = default_ffi_canvas();
    data.document_id = [4; 16];
    data.render_mode = render_mode_to_u8(acacia_ui::RenderMode::ScreenSpaceCamera);

    let status = unsafe { acacia_ui_canvas_add(FfiEntity::from(canvas_entity), &data) };
    assert_eq!(status, StatusCode::InvalidArgument);

    clear_world_ptr();
}

#[test]
fn canvas_add_rejects_world_space_without_world_placement() {
    let mut world = setup();
    set_world_ptr(&mut world as *mut World);

    let canvas_entity = world.spawn();
    let mut data = default_ffi_canvas();
    data.document_id = [5; 16];
    data.render_mode = render_mode_to_u8(acacia_ui::RenderMode::WorldSpace);

    let status = unsafe { acacia_ui_canvas_add(FfiEntity::from(canvas_entity), &data) };
    assert_eq!(status, StatusCode::InvalidArgument);

    clear_world_ptr();
}

#[test]
fn canvas_add_loads_document_through_asset_server() {
    let mut world = setup();
    let mut server = acacia_loader::AssetServer::new();
    server.register_loader(acacia_ui::UIDocumentLoader);
    let document_id = acacia_core::AssetId::new();
    let loaded = server.load_from_bytes::<acacia_ui::UIDocument>(
        document_id,
        b"<html><body><div id=\"loaded\">hi</div></body></html>",
    );
    assert!(loaded.get().is_some());
    world.insert_resource(server);
    set_world_ptr(&mut world as *mut World);

    let canvas_entity = world.spawn();
    let mut data = default_ffi_canvas();
    data.document_id = *document_id.uuid().as_bytes();

    let status = unsafe { acacia_ui_canvas_add(FfiEntity::from(canvas_entity), &data) };
    assert_eq!(status, StatusCode::Ok);

    let canvas = world
        .get_component::<acacia_ui::UICanvas>(canvas_entity)
        .expect("canvas should be added");
    assert!(
        canvas.document.get().is_some(),
        "managed UICanvas document handles should use the AssetServer handle"
    );

    clear_world_ptr();
}

#[test]
fn canvas_remove_no_component() {
    let mut world = setup();
    set_world_ptr(&mut world as *mut World);

    let e = world.spawn();
    let ffi_e = FfiEntity::from(e);
    let status = unsafe { acacia_ui_canvas_remove(ffi_e) };
    assert_eq!(status, StatusCode::ComponentNotFound);

    clear_world_ptr();
}

#[test]
fn canvas_set_markup_replaces_dom_and_queues_lifecycle_events() {
    let mut world = setup();
    set_world_ptr(&mut world as *mut World);

    let (ffi_e, e) = setup_with_canvas(&mut world);
    let markup = br#"<Panel><Button id="save">Save</Button></Panel>"#;
    let status =
        unsafe { acacia_ui_canvas_set_markup(ffi_e, markup.as_ptr(), markup.len() as i32) };
    assert_eq!(status, StatusCode::Ok);

    // The document store now holds the replacement DOM.
    let store = world.get_resource::<acacia_ui::UiDocumentStore>().unwrap();
    let state = store.get(e).expect("canvas state after set_markup");
    assert!(
        state.dom.query_selector("#save").is_some(),
        "set_markup should install the new DOM subtree"
    );

    // Replacing an existing document queues an Unmounted then a Mounted event on
    // the native UI event queue.
    let queue = world.get_resource::<acacia_ui::UiEventQueue>().unwrap();
    assert_eq!(queue.events.len(), 2);
    assert_eq!(
        queue.events[0].event_type,
        acacia_ui::UiEventType::Unmounted
    );
    assert_eq!(queue.events[1].event_type, acacia_ui::UiEventType::Mounted);

    clear_world_ptr();
}
