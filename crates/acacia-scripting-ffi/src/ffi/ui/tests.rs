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

fn query_div_handle(ffi_e: FfiEntity) -> u64 {
    let selector = b"div";
    let mut handle: u64 = 0;
    let status =
        unsafe { acacia_ui_query(ffi_e, selector.as_ptr(), selector.len() as i32, &mut handle) };
    assert_eq!(status, StatusCode::Ok);
    handle
}

fn clear_dom_dirty(world: &mut World, entity: acacia_core::Entity) {
    let store = world
        .get_resource_mut::<acacia_ui::UiDocumentStore>()
        .unwrap();
    let state = store.get_mut(entity).unwrap();
    for node in &mut state.dom.nodes {
        node.dirty = DirtyFlags::empty();
    }
}

fn node_dirty(world: &World, entity: acacia_core::Entity, dom_index: u32) -> DirtyFlags {
    let store = world.get_resource::<acacia_ui::UiDocumentStore>().unwrap();
    let state = store.get(entity).unwrap();
    state.dom.node(dom_index).dirty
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
fn free_string_valid_allocation() {
    let s = "hello world".to_owned();
    let bytes = s.into_bytes().into_boxed_slice();
    let ptr = bytes.as_ptr();
    let len = bytes.len() as i32;
    std::mem::forget(bytes);

    let status = unsafe { acacia_ui_free_string(ptr, len) };
    assert_eq!(status, StatusCode::Ok);
}

#[test]
fn free_string_null_ptr() {
    let status = unsafe { acacia_ui_free_string(std::ptr::null(), 0) };
    assert_eq!(status, StatusCode::Ok);
}

#[test]
fn free_string_zero_len() {
    let status = unsafe { acacia_ui_free_string(std::ptr::dangling::<u8>(), 0) };
    assert_eq!(status, StatusCode::Ok);
}

#[test]
fn encode_decode_element_handle_round_trip() {
    let entity_bits: u64 = 42;
    let dom_index: u32 = 7;
    let handle = encode_element_handle(entity_bits, dom_index);
    let (decoded_entity, decoded_dom) = decode_element_handle(handle);
    assert_eq!(decoded_entity, 42);
    assert_eq!(decoded_dom, 7);
}

#[test]
fn encode_decode_element_handle_max_values() {
    let entity_bits: u64 = 0xFFFF_FFFF;
    let dom_index: u32 = 0xFFFF_FFFF;
    let handle = encode_element_handle(entity_bits, dom_index);
    let (decoded_entity, decoded_dom) = decode_element_handle(handle);
    assert_eq!(decoded_entity, 0xFFFF_FFFF);
    assert_eq!(decoded_dom, 0xFFFF_FFFF);
}

#[test]
fn encode_decode_element_handle_zero() {
    let handle = encode_element_handle(0, 0);
    let (entity_index, dom_index) = decode_element_handle(handle);
    assert_eq!(entity_index, 0);
    assert_eq!(dom_index, 0);
}

#[test]
fn encode_element_handle_masks_upper_bits() {
    let entity_bits: u64 = 0x1_0000_0005;
    let handle = encode_element_handle(entity_bits, 3);
    let (decoded_entity, decoded_dom) = decode_element_handle(handle);
    assert_eq!(decoded_entity, 5);
    assert_eq!(decoded_dom, 3);
}

#[test]
fn element_get_pseudo_state_reads_dom_bits() {
    let mut world = setup();
    let (_ffi_entity, entity) = setup_with_canvas(&mut world);
    {
        let store = world
            .get_resource_mut::<acacia_ui::UiDocumentStore>()
            .unwrap();
        let state = store.get_mut(entity).unwrap();
        state.dom.node_mut(1).pseudo_state =
            acacia_ui::PseudoState::HOVER | acacia_ui::PseudoState::ACTIVE;
    }
    set_world_ptr(&mut world as *mut World);

    let handle = encode_element_handle(FfiEntity::from(entity).0, 1);
    let mut state = 0u8;
    let status = unsafe { acacia_ui_element_get_pseudo_state(handle, &mut state) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(state, 0x03);

    clear_world_ptr();
}

#[test]
fn element_get_parent_returns_parent_handle() {
    let mut world = setup();
    let (_ffi_entity, entity) = setup_with_canvas(&mut world);
    set_world_ptr(&mut world as *mut World);

    let child = encode_element_handle(FfiEntity::from(entity).0, 1);
    let mut parent = 0;
    let status = unsafe { acacia_ui_element_get_parent(child, &mut parent) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(parent, encode_element_handle(FfiEntity::from(entity).0, 0));

    clear_world_ptr();
}

#[test]
fn element_get_parent_writes_zero_for_root() {
    let mut world = setup();
    let (_ffi_entity, entity) = setup_with_canvas(&mut world);
    set_world_ptr(&mut world as *mut World);

    let root = encode_element_handle(FfiEntity::from(entity).0, 0);
    let mut parent = u64::MAX;
    let status = unsafe { acacia_ui_element_get_parent(root, &mut parent) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(parent, 0);

    clear_world_ptr();
}

#[test]
fn element_get_parent_rejects_null_output() {
    let mut world = setup();
    let (_ffi_entity, entity) = setup_with_canvas(&mut world);
    set_world_ptr(&mut world as *mut World);

    let child = encode_element_handle(FfiEntity::from(entity).0, 1);
    let status = unsafe { acacia_ui_element_get_parent(child, std::ptr::null_mut()) };
    assert_eq!(status, StatusCode::InvalidArgument);

    clear_world_ptr();
}

#[test]
fn ui_events_read_drains_queue() {
    let mut world = setup();
    let entity = world.spawn();
    world
        .get_resource_mut::<acacia_ui::UiEventQueue>()
        .unwrap()
        .push(acacia_ui::UiEvent {
            event_type: acacia_ui::UiEventType::Click,
            canvas: entity,
            dom_index: 2,
            position: [10.0, 20.0],
            delta: [1.0, -1.0],
            button: 1,
        });
    set_world_ptr(&mut world as *mut World);

    let mut out = [FfiUiEvent {
        event_type: 0,
        canvas_entity: 0,
        element_handle: 0,
        x: 0.0,
        y: 0.0,
        dx: 0.0,
        dy: 0.0,
        button: 0,
    }];
    let count = unsafe { acacia_ui_events_read(out.as_mut_ptr(), out.len() as i32) };
    assert_eq!(count, 1);
    assert_eq!(out[0].event_type, 6);
    assert_eq!(out[0].canvas_entity, FfiEntity::from(entity).0);
    assert_eq!(
        out[0].element_handle,
        encode_element_handle(FfiEntity::from(entity).0, 2)
    );
    assert_eq!((out[0].x, out[0].y), (10.0, 20.0));
    assert_eq!((out[0].dx, out[0].dy), (1.0, -1.0));
    assert_eq!(out[0].button, 1);
    assert_eq!(
        unsafe { acacia_ui_events_read(out.as_mut_ptr(), out.len() as i32) },
        0
    );

    clear_world_ptr();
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

    let (ffi_e, _) = setup_with_canvas(&mut world);
    let markup = br#"<Panel><Button id="save">Save</Button></Panel>"#;
    let status =
        unsafe { acacia_ui_canvas_set_markup(ffi_e, markup.as_ptr(), markup.len() as i32) };
    assert_eq!(status, StatusCode::Ok);

    let selector = b"#save";
    let mut handle: u64 = 0;
    let status =
        unsafe { acacia_ui_query(ffi_e, selector.as_ptr(), selector.len() as i32, &mut handle) };
    assert_eq!(status, StatusCode::Ok);
    assert_ne!(handle, 0);

    let mut out = [FfiUiEvent {
        event_type: 0,
        canvas_entity: 0,
        element_handle: 0,
        x: 0.0,
        y: 0.0,
        dx: 0.0,
        dy: 0.0,
        button: 0,
    }; 4];
    let count = unsafe { acacia_ui_events_read(out.as_mut_ptr(), out.len() as i32) };
    assert_eq!(count, 2);
    assert_eq!(out[0].event_type, acacia_ui::UiEventType::Unmounted as u8);
    assert_eq!(out[1].event_type, acacia_ui::UiEventType::Mounted as u8);

    clear_world_ptr();
}

#[test]
fn query_selector_finds_element() {
    let mut world = setup();
    set_world_ptr(&mut world as *mut World);

    let (ffi_e, _) = setup_with_canvas(&mut world);

    let selector = b"#main";
    let mut handle: u64 = 0;
    let status =
        unsafe { acacia_ui_query(ffi_e, selector.as_ptr(), selector.len() as i32, &mut handle) };
    assert_eq!(status, StatusCode::Ok);
    assert_ne!(handle, 0);

    let (_, dom_index) = decode_element_handle(handle);
    assert_eq!(dom_index, 1);

    clear_world_ptr();
}

#[test]
fn query_selector_no_match() {
    let mut world = setup();
    set_world_ptr(&mut world as *mut World);

    let (ffi_e, _) = setup_with_canvas(&mut world);

    let selector = b"#nonexistent";
    let mut handle: u64 = 0;
    let status =
        unsafe { acacia_ui_query(ffi_e, selector.as_ptr(), selector.len() as i32, &mut handle) };
    assert_eq!(status, StatusCode::ComponentNotFound);

    clear_world_ptr();
}

#[test]
fn get_text_returns_content() {
    let mut world = setup();
    set_world_ptr(&mut world as *mut World);

    let (ffi_e, _) = setup_with_canvas(&mut world);

    let selector = b"div";
    let mut handle: u64 = 0;
    unsafe { acacia_ui_query(ffi_e, selector.as_ptr(), selector.len() as i32, &mut handle) };

    let mut ptr: *const u8 = std::ptr::null();
    let mut len: i32 = 0;
    let status = unsafe { acacia_ui_element_get_text(handle, &mut ptr, &mut len) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(len, 5);

    let text =
        unsafe { std::str::from_utf8(std::slice::from_raw_parts(ptr, len as usize)).unwrap() };
    assert_eq!(text, "Hello");

    unsafe { acacia_ui_free_string(ptr, len) };

    clear_world_ptr();
}

#[test]
fn set_text_updates_content() {
    let mut world = setup();
    set_world_ptr(&mut world as *mut World);

    let (ffi_e, _) = setup_with_canvas(&mut world);

    let selector = b"div";
    let mut handle: u64 = 0;
    unsafe { acacia_ui_query(ffi_e, selector.as_ptr(), selector.len() as i32, &mut handle) };

    let new_text = b"Updated";
    let status =
        unsafe { acacia_ui_element_set_text(handle, new_text.as_ptr(), new_text.len() as i32) };
    assert_eq!(status, StatusCode::Ok);

    let mut ptr: *const u8 = std::ptr::null();
    let mut len: i32 = 0;
    let status = unsafe { acacia_ui_element_get_text(handle, &mut ptr, &mut len) };
    assert_eq!(status, StatusCode::Ok);

    let text =
        unsafe { std::str::from_utf8(std::slice::from_raw_parts(ptr, len as usize)).unwrap() };
    assert_eq!(text, "Updated");

    unsafe { acacia_ui_free_string(ptr, len) };

    clear_world_ptr();
}

#[test]
fn set_text_same_value_does_not_dirty_dom() {
    let mut world = setup();
    let (ffi_e, entity) = setup_with_canvas(&mut world);
    set_world_ptr(&mut world as *mut World);

    let handle = query_div_handle(ffi_e);
    clear_dom_dirty(&mut world, entity);

    let text = b"Hello";
    let status = unsafe { acacia_ui_element_set_text(handle, text.as_ptr(), text.len() as i32) };
    assert_eq!(status, StatusCode::Ok);
    assert!(node_dirty(&world, entity, 1).is_empty());

    clear_world_ptr();
}

#[test]
fn set_text_accepts_empty_null_pointer() {
    let mut world = setup();
    set_world_ptr(&mut world as *mut World);

    let (ffi_e, _entity) = setup_with_canvas(&mut world);

    let selector = b"div";
    let mut handle: u64 = 0;
    unsafe { acacia_ui_query(ffi_e, selector.as_ptr(), selector.len() as i32, &mut handle) };

    let status = unsafe { acacia_ui_element_set_text(handle, std::ptr::null(), 0) };
    assert_eq!(status, StatusCode::Ok);

    let mut ptr: *const u8 = std::ptr::null();
    let mut len: i32 = -1;
    let status = unsafe { acacia_ui_element_get_text(handle, &mut ptr, &mut len) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(
        len, 0,
        "empty text should be accepted from managed fixed empty arrays"
    );

    clear_world_ptr();
}

#[test]
fn add_and_has_class() {
    let mut world = setup();
    set_world_ptr(&mut world as *mut World);

    let (ffi_e, _) = setup_with_canvas(&mut world);

    let selector = b"div";
    let mut handle: u64 = 0;
    unsafe { acacia_ui_query(ffi_e, selector.as_ptr(), selector.len() as i32, &mut handle) };

    let class = b"highlight";
    let status = unsafe { acacia_ui_element_add_class(handle, class.as_ptr(), class.len() as i32) };
    assert_eq!(status, StatusCode::Ok);

    let mut result: u8 = 0;
    let status = unsafe {
        acacia_ui_element_has_class(handle, class.as_ptr(), class.len() as i32, &mut result)
    };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(result, 1);

    clear_world_ptr();
}

#[test]
fn remove_class() {
    let mut world = setup();
    set_world_ptr(&mut world as *mut World);

    let (ffi_e, _) = setup_with_canvas(&mut world);

    let selector = b"div";
    let mut handle: u64 = 0;
    unsafe { acacia_ui_query(ffi_e, selector.as_ptr(), selector.len() as i32, &mut handle) };

    let class = b"active";
    let mut result: u8 = 0;
    unsafe { acacia_ui_element_has_class(handle, class.as_ptr(), class.len() as i32, &mut result) };
    assert_eq!(result, 1);

    let status =
        unsafe { acacia_ui_element_remove_class(handle, class.as_ptr(), class.len() as i32) };
    assert_eq!(status, StatusCode::Ok);

    let mut result2: u8 = 0;
    unsafe {
        acacia_ui_element_has_class(handle, class.as_ptr(), class.len() as i32, &mut result2)
    };
    assert_eq!(result2, 0);

    clear_world_ptr();
}

#[test]
fn add_existing_class_does_not_dirty_dom() {
    let mut world = setup();
    let (ffi_e, entity) = setup_with_canvas(&mut world);
    set_world_ptr(&mut world as *mut World);

    let handle = query_div_handle(ffi_e);
    let class = b"highlight";
    let status = unsafe { acacia_ui_element_add_class(handle, class.as_ptr(), class.len() as i32) };
    assert_eq!(status, StatusCode::Ok);
    clear_dom_dirty(&mut world, entity);

    let status = unsafe { acacia_ui_element_add_class(handle, class.as_ptr(), class.len() as i32) };
    assert_eq!(status, StatusCode::Ok);
    assert!(node_dirty(&world, entity, 1).is_empty());

    clear_world_ptr();
}

#[test]
fn remove_missing_class_does_not_dirty_dom() {
    let mut world = setup();
    let (ffi_e, entity) = setup_with_canvas(&mut world);
    set_world_ptr(&mut world as *mut World);

    let handle = query_div_handle(ffi_e);
    clear_dom_dirty(&mut world, entity);

    let class = b"missing";
    let status =
        unsafe { acacia_ui_element_remove_class(handle, class.as_ptr(), class.len() as i32) };
    assert_eq!(status, StatusCode::Ok);
    assert!(node_dirty(&world, entity, 1).is_empty());

    clear_world_ptr();
}

#[test]
fn set_and_get_attribute() {
    let mut world = setup();
    set_world_ptr(&mut world as *mut World);

    let (ffi_e, _) = setup_with_canvas(&mut world);

    let selector = b"div";
    let mut handle: u64 = 0;
    unsafe { acacia_ui_query(ffi_e, selector.as_ptr(), selector.len() as i32, &mut handle) };

    let name = b"data-value";
    let value = b"42";
    let status = unsafe {
        acacia_ui_element_set_attribute(
            handle,
            name.as_ptr(),
            name.len() as i32,
            value.as_ptr(),
            value.len() as i32,
        )
    };
    assert_eq!(status, StatusCode::Ok);

    let mut ptr: *const u8 = std::ptr::null();
    let mut len: i32 = 0;
    let status = unsafe {
        acacia_ui_element_get_attribute(
            handle,
            name.as_ptr(),
            name.len() as i32,
            &mut ptr,
            &mut len,
        )
    };
    assert_eq!(status, StatusCode::Ok);

    let val =
        unsafe { std::str::from_utf8(std::slice::from_raw_parts(ptr, len as usize)).unwrap() };
    assert_eq!(val, "42");

    unsafe { acacia_ui_free_string(ptr, len) };

    clear_world_ptr();
}

#[test]
fn set_attribute_same_value_does_not_dirty_dom() {
    let mut world = setup();
    let (ffi_e, entity) = setup_with_canvas(&mut world);
    set_world_ptr(&mut world as *mut World);

    let handle = query_div_handle(ffi_e);
    let name = b"class";
    let value = b"primary disabled";
    let status = unsafe {
        acacia_ui_element_set_attribute(
            handle,
            name.as_ptr(),
            name.len() as i32,
            value.as_ptr(),
            value.len() as i32,
        )
    };
    assert_eq!(status, StatusCode::Ok);
    clear_dom_dirty(&mut world, entity);

    let status = unsafe {
        acacia_ui_element_set_attribute(
            handle,
            name.as_ptr(),
            name.len() as i32,
            value.as_ptr(),
            value.len() as i32,
        )
    };
    assert_eq!(status, StatusCode::Ok);
    assert!(node_dirty(&world, entity, 1).is_empty());

    clear_world_ptr();
}

#[test]
fn set_class_attribute_updates_selector_classes() {
    let mut world = setup();
    set_world_ptr(&mut world as *mut World);

    let (ffi_e, _) = setup_with_canvas(&mut world);

    let selector = b"div";
    let mut handle: u64 = 0;
    unsafe { acacia_ui_query(ffi_e, selector.as_ptr(), selector.len() as i32, &mut handle) };

    let name = b"class";
    let value = b"primary disabled";
    let status = unsafe {
        acacia_ui_element_set_attribute(
            handle,
            name.as_ptr(),
            name.len() as i32,
            value.as_ptr(),
            value.len() as i32,
        )
    };
    assert_eq!(status, StatusCode::Ok);

    let active = b"active";
    let primary = b"primary";
    let mut active_result: u8 = 1;
    let mut primary_result: u8 = 0;
    unsafe {
        acacia_ui_element_has_class(
            handle,
            active.as_ptr(),
            active.len() as i32,
            &mut active_result,
        )
    };
    unsafe {
        acacia_ui_element_has_class(
            handle,
            primary.as_ptr(),
            primary.len() as i32,
            &mut primary_result,
        )
    };

    assert_eq!(active_result, 0);
    assert_eq!(primary_result, 1);

    clear_world_ptr();
}

#[test]
fn set_and_get_style() {
    let mut world = setup();
    set_world_ptr(&mut world as *mut World);

    let (ffi_e, _) = setup_with_canvas(&mut world);

    let selector = b"div";
    let mut handle: u64 = 0;
    unsafe { acacia_ui_query(ffi_e, selector.as_ptr(), selector.len() as i32, &mut handle) };

    let prop = b"color";
    let val = b"red";
    let status = unsafe {
        acacia_ui_element_set_style(
            handle,
            prop.as_ptr(),
            prop.len() as i32,
            val.as_ptr(),
            val.len() as i32,
        )
    };
    assert_eq!(status, StatusCode::Ok);

    let mut ptr: *const u8 = std::ptr::null();
    let mut len: i32 = 0;
    let status = unsafe {
        acacia_ui_element_get_style(handle, prop.as_ptr(), prop.len() as i32, &mut ptr, &mut len)
    };
    assert_eq!(status, StatusCode::Ok);

    let result =
        unsafe { std::str::from_utf8(std::slice::from_raw_parts(ptr, len as usize)).unwrap() };
    assert_eq!(result, "red");

    unsafe { acacia_ui_free_string(ptr, len) };

    clear_world_ptr();
}

#[test]
fn get_missing_style_writes_empty_output() {
    let mut world = setup();
    set_world_ptr(&mut world as *mut World);

    let (ffi_e, _) = setup_with_canvas(&mut world);

    let selector = b"div";
    let mut handle: u64 = 0;
    unsafe { acacia_ui_query(ffi_e, selector.as_ptr(), selector.len() as i32, &mut handle) };

    let prop = b"background-color";
    let mut ptr: *const u8 = std::ptr::dangling();
    let mut len: i32 = 123;
    let status = unsafe {
        acacia_ui_element_get_style(handle, prop.as_ptr(), prop.len() as i32, &mut ptr, &mut len)
    };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(len, 0);

    clear_world_ptr();
}

#[test]
fn set_style_same_value_does_not_dirty_dom() {
    let mut world = setup();
    let (ffi_e, entity) = setup_with_canvas(&mut world);
    set_world_ptr(&mut world as *mut World);

    let handle = query_div_handle(ffi_e);
    let prop = b"color";
    let value = b"red";
    let status = unsafe {
        acacia_ui_element_set_style(
            handle,
            prop.as_ptr(),
            prop.len() as i32,
            value.as_ptr(),
            value.len() as i32,
        )
    };
    assert_eq!(status, StatusCode::Ok);
    clear_dom_dirty(&mut world, entity);

    let status = unsafe {
        acacia_ui_element_set_style(
            handle,
            prop.as_ptr(),
            prop.len() as i32,
            value.as_ptr(),
            value.len() as i32,
        )
    };
    assert_eq!(status, StatusCode::Ok);
    assert!(node_dirty(&world, entity, 1).is_empty());

    clear_world_ptr();
}
