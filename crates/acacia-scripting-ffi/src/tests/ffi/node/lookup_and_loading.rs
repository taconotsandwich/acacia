#[test]
fn node_find_by_name_skips_raw_entities() {
    let mut world = setup_node_world();
    let raw = world.spawn();
    world.add_component(raw, Name::new("Target"));
    assert!(set_world_ptr(&mut world as *mut World));
    let node = create_3d_node_ffi();
    let node_entity = acacia_core::Entity::from(node);
    world.add_component(node_entity, Name::new("Target"));

    let found = unsafe { acacia_node_find_by_name(b"Target".as_ptr(), 6) };

    assert_eq!(found, node);
    clear_world_ptr();
}

#[test]
fn node_find_by_name_rejects_invalid_search_text() {
    assert_eq!(
        unsafe { acacia_node_find_by_name(std::ptr::null(), 0) },
        FfiEntity(0)
    );
    assert_eq!(
        unsafe { acacia_node_find_by_name(b" ".as_ptr(), 1) },
        FfiEntity(0)
    );
}

#[test]
fn node_find_by_tag_skips_raw_entities() {
    let mut world = setup_node_world();
    let raw = world.spawn();
    world.add_component(raw, GameTag::new("Enemy"));
    assert!(set_world_ptr(&mut world as *mut World));
    let node = create_3d_node_ffi();
    let node_entity = acacia_core::Entity::from(node);
    world.add_component(node_entity, GameTag::new("Enemy"));

    let mut out = [FfiEntity(0); 1];
    let count = unsafe { acacia_node_find_by_tag(b"Enemy".as_ptr(), 5, out.as_mut_ptr(), 1) };

    assert_eq!(count, 1);
    assert_eq!(out[0], node);
    clear_world_ptr();
}

#[test]
fn node_find_by_tag_rejects_invalid_search_text_and_buffer_shape() {
    let mut out = [FfiEntity(0); 1];
    assert_eq!(
        unsafe { acacia_node_find_by_tag(std::ptr::null(), 0, out.as_mut_ptr(), 1) },
        0
    );
    assert_eq!(
        unsafe { acacia_node_find_by_tag(b" ".as_ptr(), 1, out.as_mut_ptr(), 1) },
        0
    );
    assert_eq!(
        unsafe { acacia_node_find_by_tag(b"Enemy".as_ptr(), 5, out.as_mut_ptr(), -1) },
        0
    );
}

#[test]
fn node_groups_reject_blank_group_names() {
    let mut world = setup_node_world();
    let node = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    assert!(set_world_ptr(&mut world as *mut World));

    assert_eq!(
        unsafe { acacia_node_group_add(FfiEntity::from(node), b" ".as_ptr(), 1) },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        unsafe { acacia_node_group_remove(FfiEntity::from(node), b" ".as_ptr(), 1) },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        unsafe { acacia_node_group_contains(FfiEntity::from(node), b" ".as_ptr(), 1) },
        FfiBool::FALSE
    );
    assert_eq!(
        unsafe { acacia_node_find_by_group(b" ".as_ptr(), 1, std::ptr::null_mut(), 0) },
        0
    );

    clear_world_ptr();
}

#[test]
fn node_find_by_group_batch_counts_and_writes_fixed_stride() {
    let mut world = setup_node_world();
    let enemy_a = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let enemy_b = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let ally = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let raw = world.spawn();
    assert!(set_world_ptr(&mut world as *mut World));

    assert_eq!(
        unsafe { acacia_node_group_add(FfiEntity::from(enemy_a), b"Enemy".as_ptr(), 5) },
        StatusCode::Ok
    );
    assert_eq!(
        unsafe { acacia_node_group_add(FfiEntity::from(enemy_b), b"Enemy".as_ptr(), 5) },
        StatusCode::Ok
    );
    assert_eq!(
        unsafe { acacia_node_group_add(FfiEntity::from(ally), b"Ally".as_ptr(), 4) },
        StatusCode::Ok
    );
    world.add_component(raw, NodeGroups(vec!["Enemy".to_string()]));

    let group_bytes = b"EnemyAllyEnemy";
    let offsets = [0, 5, 9];
    let lengths = [5, 4, 5];
    let mut out = [FfiEntity(0); 6];
    let mut counts = [0; 3];

    let status = unsafe {
        acacia_node_find_by_group_batch(
            group_bytes.as_ptr(),
            group_bytes.len() as i32,
            offsets.as_ptr(),
            lengths.as_ptr(),
            out.as_mut_ptr(),
            counts.as_mut_ptr(),
            2,
            3,
        )
    };

    assert_eq!(status, StatusCode::Ok);
    assert_eq!(counts, [2, 1, 2]);
    assert_eq!(
        &out[0..2],
        &[FfiEntity::from(enemy_a), FfiEntity::from(enemy_b)]
    );
    assert_eq!(out[2], FfiEntity::from(ally));
    assert_eq!(
        &out[4..6],
        &[FfiEntity::from(enemy_a), FfiEntity::from(enemy_b)]
    );
    clear_world_ptr();
}

#[test]
fn node_find_by_group_batch_supports_count_only() {
    let mut world = setup_node_world();
    let enemy_a = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let enemy_b = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    assert!(set_world_ptr(&mut world as *mut World));

    assert_eq!(
        unsafe { acacia_node_group_add(FfiEntity::from(enemy_a), b"Enemy".as_ptr(), 5) },
        StatusCode::Ok
    );
    assert_eq!(
        unsafe { acacia_node_group_add(FfiEntity::from(enemy_b), b"Enemy".as_ptr(), 5) },
        StatusCode::Ok
    );

    let group_bytes = b"EnemyGhost";
    let offsets = [0, 5];
    let lengths = [5, 5];
    let mut counts = [0; 2];
    let status = unsafe {
        acacia_node_find_by_group_batch(
            group_bytes.as_ptr(),
            group_bytes.len() as i32,
            offsets.as_ptr(),
            lengths.as_ptr(),
            std::ptr::null_mut(),
            counts.as_mut_ptr(),
            0,
            2,
        )
    };

    assert_eq!(status, StatusCode::Ok);
    assert_eq!(counts, [2, 0]);
    clear_world_ptr();
}

#[test]
fn node_find_by_group_batch_reports_total_count_when_truncated() {
    let mut world = setup_node_world();
    let enemy_a = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    let enemy_b = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    assert!(set_world_ptr(&mut world as *mut World));

    assert_eq!(
        unsafe { acacia_node_group_add(FfiEntity::from(enemy_a), b"Enemy".as_ptr(), 5) },
        StatusCode::Ok
    );
    assert_eq!(
        unsafe { acacia_node_group_add(FfiEntity::from(enemy_b), b"Enemy".as_ptr(), 5) },
        StatusCode::Ok
    );

    let mut out = [FfiEntity(0); 1];
    let mut counts = [0; 1];
    let status = unsafe {
        acacia_node_find_by_group_batch(
            b"Enemy".as_ptr(),
            5,
            [0].as_ptr(),
            [5].as_ptr(),
            out.as_mut_ptr(),
            counts.as_mut_ptr(),
            1,
            1,
        )
    };

    assert_eq!(status, StatusCode::Ok);
    assert_eq!(counts, [2]);
    assert_eq!(out[0], FfiEntity::from(enemy_a));
    clear_world_ptr();
}

#[test]
fn node_find_by_group_batch_rejects_invalid_inputs() {
    let mut world = setup_node_world();
    assert!(set_world_ptr(&mut world as *mut World));

    let offsets = [0];
    let lengths = [5];
    let mut counts = [0; 1];
    let mut out = [FfiEntity(0); 1];

    assert_eq!(
        unsafe {
            acacia_node_find_by_group_batch(
                std::ptr::null(),
                5,
                offsets.as_ptr(),
                lengths.as_ptr(),
                out.as_mut_ptr(),
                counts.as_mut_ptr(),
                1,
                1,
            )
        },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        unsafe {
            acacia_node_find_by_group_batch(
                b"Enemy".as_ptr(),
                5,
                offsets.as_ptr(),
                lengths.as_ptr(),
                out.as_mut_ptr(),
                std::ptr::null_mut(),
                1,
                1,
            )
        },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        unsafe {
            acacia_node_find_by_group_batch(
                b"Enemy".as_ptr(),
                5,
                offsets.as_ptr(),
                lengths.as_ptr(),
                std::ptr::null_mut(),
                counts.as_mut_ptr(),
                1,
                1,
            )
        },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        unsafe {
            acacia_node_find_by_group_batch(
                b"Enemy".as_ptr(),
                5,
                offsets.as_ptr(),
                lengths.as_ptr(),
                out.as_mut_ptr(),
                counts.as_mut_ptr(),
                -1,
                1,
            )
        },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        unsafe {
            acacia_node_find_by_group_batch(
                b" ".as_ptr(),
                1,
                [0].as_ptr(),
                [1].as_ptr(),
                out.as_mut_ptr(),
                counts.as_mut_ptr(),
                1,
                1,
            )
        },
        StatusCode::InvalidArgument
    );

    clear_world_ptr();
}

#[test]
fn node_find_by_id_rejects_empty_id_before_world_access() {
    clear_world_ptr();
    let mut out = FfiEntity(0);
    let empty = uuid::Uuid::nil();

    let status = unsafe { acacia_node_find_by_id(empty.as_bytes().as_ptr(), &mut out) };

    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_load_null_ptr_returns_invalid_argument() {
    let mut root = FfiEntity(0);
    let mut out = [0u8; 16];
    let status = unsafe { acacia_node_load(std::ptr::null(), 0, &mut root, out.as_mut_ptr()) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_load_negative_len_returns_invalid_argument() {
    let path = "test";
    let mut root = FfiEntity(0);
    let mut out = [0u8; 16];
    let status = unsafe { acacia_node_load(path.as_ptr(), -1, &mut root, out.as_mut_ptr()) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_load_blank_path_returns_invalid_argument() {
    let path = " ";
    let mut root = FfiEntity(0);
    let mut out = [0u8; 16];
    let status = unsafe {
        acacia_node_load(
            path.as_ptr(),
            path.len() as i32,
            &mut root,
            out.as_mut_ptr(),
        )
    };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_load_null_out_returns_invalid_argument() {
    let path = "test.acacia";
    let status = unsafe {
        acacia_node_load(
            path.as_ptr(),
            path.len() as i32,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_load_valid_returns_error_without_world() {
    let path = "Nodes/Main.acacia";
    let mut root = FfiEntity(0);
    let mut out = [0u8; 16];
    let status = unsafe {
        acacia_node_load(
            path.as_ptr(),
            path.len() as i32,
            &mut root,
            out.as_mut_ptr(),
        )
    };
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn node_load_async_null_returns_zero() {
    let handle = unsafe { acacia_node_load_async(std::ptr::null(), 0) };
    assert_eq!(handle, 0);
}

#[test]
fn node_load_async_negative_len_returns_zero() {
    let path = "test";
    let handle = unsafe { acacia_node_load_async(path.as_ptr(), -1) };
    assert_eq!(handle, 0);
}

#[test]
fn node_load_async_blank_path_returns_zero() {
    let path = " ";
    let handle = unsafe { acacia_node_load_async(path.as_ptr(), path.len() as i32) };
    assert_eq!(handle, 0);
}

#[test]
fn node_load_async_valid_returns_zero_without_world() {
    let path = "Nodes/Main.acacia";
    let handle = unsafe { acacia_node_load_async(path.as_ptr(), path.len() as i32) };
    assert_eq!(handle, 0);
}

#[test]
fn node_unload_null_returns_invalid_argument() {
    let status = unsafe { acacia_node_unload(std::ptr::null()) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_unload_empty_id_returns_invalid_argument() {
    let id = uuid::Uuid::nil();
    let status = unsafe { acacia_node_unload(id.as_bytes().as_ptr()) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_unload_without_world_returns_error() {
    let id = uuid::Uuid::new_v4();
    let status = unsafe { acacia_node_unload(id.as_bytes().as_ptr()) };
    assert_eq!(status, StatusCode::InternalError);
}

#[test]
fn node_get_loaded_count_without_world() {
    let count = acacia_node_get_loaded_count();
    assert_eq!(count, 0);
}

#[test]
fn node_get_loaded_ids_null_returns_negative() {
    let count = unsafe { acacia_node_get_loaded_ids(std::ptr::null_mut(), 16) };
    assert_eq!(count, -1);
}

#[test]
fn node_load_get_node_id_invalid_handle() {
    let mut out = [0u8; 16];
    let status = unsafe { acacia_node_load_get_node_id(99999, out.as_mut_ptr()) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_load_get_node_id_null_out() {
    let status = unsafe { acacia_node_load_get_node_id(99999, std::ptr::null_mut()) };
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
    use acacia_scripting_core::FfiEntity;
    let status = unsafe {
        acacia_node_clone(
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
            std::ptr::null_mut(),
        )
    };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_clone_rejects_invalid_transform_before_world_access() {
    use acacia_scripting_core::FfiEntity;
    let mut out = FfiEntity(0);
    let status = unsafe {
        acacia_node_clone(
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
            &mut out as *mut FfiEntity,
        )
    };
    assert_eq!(status, StatusCode::InvalidArgument);

    let status = unsafe {
        acacia_node_clone(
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
            &mut out as *mut FfiEntity,
        )
    };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn node_clone_without_world_returns_error() {
    use acacia_scripting_core::FfiEntity;
    let mut out = FfiEntity(0);
    let status = unsafe {
        acacia_node_clone(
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
            &mut out as *mut FfiEntity,
        )
    };
    assert_eq!(status, StatusCode::InternalError);
}
