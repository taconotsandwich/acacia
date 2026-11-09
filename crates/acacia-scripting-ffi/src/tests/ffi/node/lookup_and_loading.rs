#[test]
fn node_find_by_name_skips_raw_entities() {
    let mut world = setup_node_world();
    let raw = world.spawn();
    world.add_component(raw, Name::new("Target"));
    enter_world(&mut world, |scope| {
        let node = create_3d_node_ffi();
        let node_entity = acacia_core::Entity::from(node);
        scope.with_mut(|world| world.add_component(node_entity, Name::new("Target")));

        // SAFETY: the literal is 6 readable bytes.
        let found = unsafe { acacia_node_find_by_name(b"Target".as_ptr(), 6, 0) };

        assert_eq!(found, node);
    })
    .expect("no world is bound");
}

#[test]
fn node_find_by_name_skips_inactive_nodes_unless_included() {
    let mut world = setup_node_world();
    let hidden = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let shown = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let parent = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let child = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    world.add_component(hidden, Name::new("Target"));
    world.add_component(shown, Name::new("Target"));
    world.add_component(child, Name::new("Child"));
    world.set_parent(child, parent);
    world.set_active(hidden, false);
    world.set_active(parent, false);
    enter_world(&mut world, |_| {
        let find = |name: &[u8], activity: u8| {
            // SAFETY: `name` is a live slice of `name.len()` readable bytes.
            unsafe { acacia_node_find_by_name(name.as_ptr(), name.len() as i32, activity) }
        };

        assert_eq!(find(b"Target", 0), shown.into());
        assert_eq!(find(b"Target", 1), hidden.into());
        assert_eq!(find(b"Child", 0), FfiEntity(0));
        assert_eq!(find(b"Child", 1), child.into());
        assert_eq!(find(b"Target", 2), FfiEntity(0));
    })
    .expect("no world is bound");
}

#[test]
fn node_find_by_name_rejects_invalid_search_text() {
    // SAFETY: null with length 0 is an empty buffer.
    let empty = unsafe { acacia_node_find_by_name(std::ptr::null(), 0, 0) };
    assert_eq!(empty, FfiEntity(0));
    // SAFETY: the literal is 1 readable byte.
    let blank = unsafe { acacia_node_find_by_name(b" ".as_ptr(), 1, 0) };
    assert_eq!(blank, FfiEntity(0));
}

#[test]
fn node_find_by_id_rejects_empty_id_before_world_access() {
    let mut out = FfiEntity(0);
    let empty = uuid::Uuid::nil();

    let status = acacia_node_find_by_id(Some(empty.as_bytes()), Out::from(&mut out));

    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_load_null_ptr_returns_invalid_argument() {
    let mut root = FfiEntity(0);
    let mut out = [0_u8; 16];
    // SAFETY: null with length 0 is an empty buffer.
    let status = unsafe {
        acacia_node_load(
            std::ptr::null(),
            0,
            Out::from(&mut root),
            Out::from(&mut out),
        )
    };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_load_negative_len_returns_invalid_argument() {
    let path = "test";
    let mut root = FfiEntity(0);
    let mut out = [0_u8; 16];
    // SAFETY: the export rejects the negative length before reading `path`.
    let status =
        unsafe { acacia_node_load(path.as_ptr(), -1, Out::from(&mut root), Out::from(&mut out)) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_load_blank_path_returns_invalid_argument() {
    let path = " ";
    let mut root = FfiEntity(0);
    let mut out = [0_u8; 16];
    // SAFETY: `path` is a live str of `path.len()` readable bytes.
    let status = unsafe {
        acacia_node_load(
            path.as_ptr(),
            path.len() as i32,
            Out::from(&mut root),
            Out::from(&mut out),
        )
    };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_load_null_out_returns_invalid_argument() {
    let path = "test.acacia";
    // SAFETY: `path` is a live str of `path.len()` readable bytes.
    let status =
        unsafe { acacia_node_load(path.as_ptr(), path.len() as i32, Out::null(), Out::null()) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_load_valid_returns_error_without_world() {
    let path = "Nodes/Main.acacia";
    let mut root = FfiEntity(0);
    let mut out = [0_u8; 16];
    // SAFETY: `path` is a live str of `path.len()` readable bytes.
    let status = unsafe {
        acacia_node_load(
            path.as_ptr(),
            path.len() as i32,
            Out::from(&mut root),
            Out::from(&mut out),
        )
    };
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn node_load_async_null_returns_zero() {
    // SAFETY: null with length 0 is an empty buffer.
    let handle = unsafe { acacia_node_load_async(std::ptr::null(), 0) };
    assert_eq!(handle, 0);
}

#[test]
fn node_load_async_negative_len_returns_zero() {
    let path = "test";
    // SAFETY: the export rejects the negative length before reading `path`.
    let handle = unsafe { acacia_node_load_async(path.as_ptr(), -1) };
    assert_eq!(handle, 0);
}

#[test]
fn node_load_async_blank_path_returns_zero() {
    let path = " ";
    // SAFETY: `path` is a live str of `path.len()` readable bytes.
    let handle = unsafe { acacia_node_load_async(path.as_ptr(), path.len() as i32) };
    assert_eq!(handle, 0);
}

#[test]
fn node_load_async_valid_returns_zero_without_world() {
    let path = "Nodes/Main.acacia";
    // SAFETY: `path` is a live str of `path.len()` readable bytes.
    let handle = unsafe { acacia_node_load_async(path.as_ptr(), path.len() as i32) };
    assert_eq!(handle, 0);
}

#[test]
fn node_unload_null_returns_invalid_argument() {
    let status = acacia_node_unload(None);
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_unload_empty_id_returns_invalid_argument() {
    let id = uuid::Uuid::nil();
    let status = acacia_node_unload(Some(id.as_bytes()));
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_unload_without_world_returns_error() {
    let id = uuid::Uuid::new_v4();
    let status = acacia_node_unload(Some(id.as_bytes()));
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn node_get_loaded_count_without_world() {
    let count = acacia_node_get_loaded_count();
    assert_eq!(count, 0);
}

#[test]
fn node_get_loaded_ids_null_returns_negative() {
    // SAFETY: the export rejects null with a nonzero length before writing.
    let count = unsafe { acacia_node_get_loaded_ids(std::ptr::null_mut(), 16) };
    assert_eq!(count, -1);
}

#[test]
fn node_load_get_node_id_invalid_handle() {
    let (status, _) = out_value(|out| acacia_node_load_get_node_id(99999, out));
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_load_get_node_id_null_out() {
    let status = acacia_node_load_get_node_id(99999, Out::null());
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_load_progress_invalid_handle() {
    let progress = acacia_node_load_progress(99999);
    assert_eq!(progress, 0.0);
}

#[test]
fn node_load_is_ready_invalid_handle() {
    let ready = acacia_node_load_is_ready(99999);
    assert_eq!(ready, 0);
}

#[test]
fn node_load_is_complete_invalid_handle() {
    let complete = acacia_node_load_is_complete(99999);
    assert_eq!(complete, 0);
}

#[test]
fn node_load_allow_activation_invalid_handle() {
    let status = acacia_node_load_allow_activation(99999);
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_load_cancel_invalid_handle() {
    let status = acacia_node_load_cancel(99999);
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_load_dispose_invalid_handle_returns_invalid_argument() {
    let status = acacia_node_load_dispose(99999);
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_clone_null_out_returns_invalid_argument() {
    let status = acacia_node_clone(
        FfiEntity(1),
        FfiEntity(0),
        0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
        0,
        Out::null(),
    );
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_clone_rejects_invalid_transform_before_world_access() {
    let mut out = FfiEntity(0);
    let status = acacia_node_clone(
        FfiEntity(1),
        FfiEntity(0),
        0,
        f32::NAN,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
        1,
        Out::from(&mut out),
    );
    assert_eq!(status, StatusCode::InvalidArgument);

    let status = acacia_node_clone(
        FfiEntity(1),
        FfiEntity(0),
        0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        1,
        Out::from(&mut out),
    );
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_clone_without_world_returns_error() {
    let (status, _) = clone_node(FfiEntity(1), None);
    assert_eq!(status, StatusCode::InternalError);
}
