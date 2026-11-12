use acacia_scripting_core::error_buffer::peek_last_error;

#[test]
fn find_by_id_null_required_args_name_the_argument() {
    let id = *uuid::Uuid::new_v4().as_bytes();
    let mut out = FfiEntity(0);

    assert_eq!(
        acacia_node_find_by_id(None, Out::from(&mut out)),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "node_id_ptr: null pointer");
    assert_eq!(
        acacia_node_find_by_id(Some(&id), Out::null()),
        StatusCode::InvalidArgument
    );
    assert_eq!(peek_last_error(), "out_entity: null pointer");
}

#[test]
fn find_by_name_null_with_length_returns_null_entity() {
    // SAFETY: the export rejects null with a nonzero length before reading.
    let found = unsafe { acacia_node_find_by_name(std::ptr::null(), 3, 0) };

    assert_eq!(found, FfiEntity(0));
    assert_eq!(peek_last_error(), "name_ptr: null pointer with length 3");
}

#[test]
fn tags_change_null_empty_names_replace_with_no_tags() {
    let mut world = tag_world();
    let node = acacia_node::create_node(&mut world, acacia_node::NodeDimension::D3);
    world.set_tags(node, ["Ghost"]).unwrap();
    enter_world(&mut world, |_| {
        let node = FfiEntity::from(node);
        // SAFETY: null with length 0 is an empty buffer.
        let status = unsafe { acacia_node_tags_change(node, std::ptr::null(), 0, 0) };

        assert_eq!(status, StatusCode::Ok);
        assert_eq!(tags_size_query(node), 0);
    })
    .expect("no world is bound");
}

#[test]
fn get_loaded_ids_null_empty_buffer_writes_none() {
    let mut world = setup_node_world();
    add_loaded_graph(&mut world);
    enter_world(&mut world, |_| {
        // SAFETY: null with capacity 0 is an empty buffer.
        let written = unsafe { acacia_node_get_loaded_ids(std::ptr::null_mut(), 0) };

        assert_eq!(written, 0);
    })
    .expect("no world is bound");
}
