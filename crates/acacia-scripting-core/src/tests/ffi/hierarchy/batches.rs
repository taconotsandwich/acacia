#[test]
fn parent_batches_deferred_read_through_and_flush() {
    use crate::script_commands::{
        apply_core_commands, begin_script_overlay, end_script_overlay, enter_deferred,
        exit_deferred, take_commands,
    };

    let mut world = setup();
    enter_world(&mut world, |scope| {
        let parent = acacia_entity_create();
        let child = acacia_entity_create();
        let children = [child];
        let parents = [parent];
        let mut statuses = [StatusCode::InternalError];

        enter_deferred();
        begin_script_overlay();

        // SAFETY: each pointer is a live local buffer of the length passed with it.
        let status = unsafe {
            acacia_entity_set_parent_batch(
                children.as_ptr(),
                parents.as_ptr(),
                statuses.as_mut_ptr(),
                children.len(),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(statuses, [StatusCode::Ok]);

        let mut parent_out = [FfiEntity(0)];
        // SAFETY: each pointer is a live local buffer of the length passed with it.
        let status = unsafe {
            acacia_entity_get_parent_batch(
                children.as_ptr(),
                parent_out.as_mut_ptr(),
                children.len(),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(parent_out, [parent]);
        scope.with_mut(|world| {
            assert!(
                world
                    .get_component::<acacia_ecs::hierarchy::Parent>(acacia_core::Entity::from(
                        child
                    ))
                    .is_none()
            );
        });

        end_script_overlay();
        exit_deferred();
        let commands = take_commands();
        scope.with_mut(|world| apply_core_commands(world, commands));

        scope.with_mut(|world| {
            assert_eq!(
                parent_of(world, child),
                Some(acacia_core::Entity::from(parent))
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn set_parent_batch_reports_partial_failures() {
    let mut world = setup();
    enter_world(&mut world, |_| {
        let parent = acacia_entity_create();
        let child = acacia_entity_create();
        let dead_parent = acacia_entity_create();
        crate::ffi::entity::acacia_entity_destroy(dead_parent);

        let children = [child, parent, child];
        let parents = [parent, parent, dead_parent];
        let mut statuses = [StatusCode::Ok; 3];
        // SAFETY: each pointer is a live local buffer of the length passed with it.
        let status = unsafe {
            acacia_entity_set_parent_batch(
                children.as_ptr(),
                parents.as_ptr(),
                statuses.as_mut_ptr(),
                children.len(),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(
            statuses,
            [
                StatusCode::Ok,
                StatusCode::InvalidArgument,
                StatusCode::EntityDead
            ]
        );
    })
    .expect("no world is bound");
}

#[test]
fn deferred_set_parent_batch_rejects_pending_cycle() {
    use crate::script_commands::{
        apply_core_commands, begin_script_overlay, end_script_overlay, enter_deferred,
        exit_deferred, take_commands,
    };

    let mut world = setup();
    enter_world(&mut world, |scope| {
        let first = acacia_entity_create();
        let second = acacia_entity_create();
        let children = [second, first];
        let parents = [first, second];
        let mut statuses = [StatusCode::InternalError; 2];

        enter_deferred();
        begin_script_overlay();
        // SAFETY: each pointer is a live local buffer of the length passed with it.
        let status = unsafe {
            acacia_entity_set_parent_batch(
                children.as_ptr(),
                parents.as_ptr(),
                statuses.as_mut_ptr(),
                children.len(),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(statuses, [StatusCode::Ok, StatusCode::InvalidArgument]);
        assert_eq!(acacia_entity_get_parent(second), first);
        assert_eq!(acacia_entity_get_parent(first), FfiEntity(0));

        end_script_overlay();
        exit_deferred();
        let commands = take_commands();
        assert_eq!(commands.len(), 1);
        scope.with_mut(|world| apply_core_commands(world, commands));

        scope.with_mut(|world| {
            assert_eq!(
                parent_of(world, second),
                Some(acacia_core::Entity::from(first))
            );
        });
        scope.with_mut(|world| assert!(parent_of(world, first).is_none()));
    })
    .expect("no world is bound");
}

#[test]
fn remove_parent_batch_reports_statuses() {
    let mut world = setup();
    enter_world(&mut world, |_| {
        let parent = acacia_entity_create();
        let child_a = acacia_entity_create();
        let child_b = acacia_entity_create();
        acacia_entity_set_parent(child_a, parent);
        acacia_entity_set_parent(child_b, parent);

        let children = [child_a, child_b];
        let mut statuses = [StatusCode::InternalError; 2];
        // SAFETY: each pointer is a live local buffer of the length passed with it.
        let status = unsafe {
            acacia_entity_remove_parent_batch(
                children.as_ptr(),
                statuses.as_mut_ptr(),
                children.len(),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(statuses, [StatusCode::Ok, StatusCode::Ok]);

        let mut parents = [parent; 2];
        // SAFETY: each pointer is a live local buffer of the length passed with it.
        let status = unsafe {
            acacia_entity_get_parent_batch(children.as_ptr(), parents.as_mut_ptr(), children.len())
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(parents, [FfiEntity(0), FfiEntity(0)]);
    })
    .expect("no world is bound");
}

#[test]
fn child_lookup_batches_return_counts_and_indexed_children() {
    let mut world = setup();
    enter_world(&mut world, |_| {
        let parent = acacia_entity_create();
        let empty = acacia_entity_create();
        let child_a = acacia_entity_create();
        let child_b = acacia_entity_create();
        acacia_entity_set_parent(child_a, parent);
        acacia_entity_set_parent(child_b, parent);

        let count_entities = [parent, empty];
        let mut counts = [-1; 2];
        // SAFETY: each pointer is a live local buffer of the length passed with it.
        let status = unsafe {
            acacia_entity_get_child_count_batch(
                count_entities.as_ptr(),
                counts.as_mut_ptr(),
                count_entities.len(),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(counts, [2, 0]);

        let child_entities = [parent, parent, parent, parent, empty];
        let indices = [0, 1, 2, -1, 0];
        let mut children = [parent; 5];
        // SAFETY: each pointer is a live local buffer of the length passed with it.
        let status = unsafe {
            acacia_entity_get_child_batch(
                child_entities.as_ptr(),
                indices.as_ptr(),
                children.as_mut_ptr(),
                child_entities.len(),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            children,
            [child_a, child_b, FfiEntity(0), FfiEntity(0), FfiEntity(0)]
        );
    })
    .expect("no world is bound");
}

#[test]
fn children_batch_enumerates_fixed_stride_slots() {
    let mut world = setup();
    enter_world(&mut world, |_| {
        let parent = acacia_entity_create();
        let empty = acacia_entity_create();
        let child_a = acacia_entity_create();
        let child_b = acacia_entity_create();
        acacia_entity_set_parent(child_a, parent);
        acacia_entity_set_parent(child_b, parent);

        let parents = [parent, empty];
        let sentinel = FfiEntity(u64::MAX);
        let mut children = [sentinel; 4];
        let mut counts = [-1; 2];

        // SAFETY: each pointer is a live local buffer of the length passed with it.
        let status = unsafe {
            acacia_entity_get_children_batch(
                parents.as_ptr(),
                children.as_mut_ptr(),
                counts.as_mut_ptr(),
                2,
                parents.len(),
            )
        };

        assert_eq!(status, StatusCode::Ok);
        assert_eq!(counts, [2, 0]);
        assert_eq!(children, [child_a, child_b, sentinel, sentinel]);
    })
    .expect("no world is bound");
}

#[test]
fn children_batch_truncates_to_stride_capacity() {
    let mut world = setup();
    enter_world(&mut world, |_| {
        let parent = acacia_entity_create();
        let child_a = acacia_entity_create();
        let child_b = acacia_entity_create();
        acacia_entity_set_parent(child_a, parent);
        acacia_entity_set_parent(child_b, parent);

        let parents = [parent];
        let mut children = [FfiEntity(0); 1];
        let mut counts = [-1; 1];

        // SAFETY: each pointer is a live local buffer of the length passed with it.
        let status = unsafe {
            acacia_entity_get_children_batch(
                parents.as_ptr(),
                children.as_mut_ptr(),
                counts.as_mut_ptr(),
                1,
                parents.len(),
            )
        };

        assert_eq!(status, StatusCode::Ok);
        assert_eq!(counts, [1]);
        assert_eq!(children, [child_a]);
    })
    .expect("no world is bound");
}

#[test]
fn children_batch_no_world_returns_internal_error() {
    let parent = FfiEntity(1);
    let mut children = [FfiEntity(u64::MAX); 2];
    let mut counts = [-1; 1];

    // SAFETY: each pointer is a live local buffer of the length passed with it.
    let status = unsafe {
        acacia_entity_get_children_batch(&parent, children.as_mut_ptr(), counts.as_mut_ptr(), 2, 1)
    };

    assert_eq!(status, StatusCode::InternalError);
    assert_eq!(counts, [0]);
}

#[test]
fn hierarchy_batch_null_pointers_return_invalid_argument() {
    let entity = FfiEntity(1);
    let entities = [entity];
    let parents = [FfiEntity(2)];
    let indices = [0];
    let mut out_entities = [FfiEntity(0)];
    let mut out_counts = [0];
    let mut statuses = [StatusCode::Ok];

    assert_eq!(
        // SAFETY: the null pointer is rejected unread; the others are live local buffers.
        unsafe {
            acacia_entity_get_parent_batch(
                std::ptr::null(),
                out_entities.as_mut_ptr(),
                entities.len(),
            )
        },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        // SAFETY: the null pointer is rejected unread; the others are live local buffers.
        unsafe {
            acacia_entity_get_parent_batch(entities.as_ptr(), std::ptr::null_mut(), entities.len())
        },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        // SAFETY: the null pointer is rejected unread; the others are live local buffers.
        unsafe {
            acacia_entity_set_parent_batch(
                std::ptr::null(),
                parents.as_ptr(),
                statuses.as_mut_ptr(),
                entities.len(),
            )
        },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        // SAFETY: the null pointer is rejected unread; the others are live local buffers.
        unsafe {
            acacia_entity_set_parent_batch(
                entities.as_ptr(),
                std::ptr::null(),
                statuses.as_mut_ptr(),
                entities.len(),
            )
        },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        // SAFETY: the null pointer is rejected unread; the others are live local buffers.
        unsafe {
            acacia_entity_remove_parent_batch(
                std::ptr::null(),
                statuses.as_mut_ptr(),
                entities.len(),
            )
        },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        // SAFETY: the null pointer is rejected unread; the others are live local buffers.
        unsafe {
            acacia_entity_get_child_count_batch(
                std::ptr::null(),
                out_counts.as_mut_ptr(),
                entities.len(),
            )
        },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        // SAFETY: the null pointer is rejected unread; the others are live local buffers.
        unsafe {
            acacia_entity_get_child_count_batch(
                entities.as_ptr(),
                std::ptr::null_mut(),
                entities.len(),
            )
        },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        // SAFETY: the null pointer is rejected unread; the others are live local buffers.
        unsafe {
            acacia_entity_get_child_batch(
                std::ptr::null(),
                indices.as_ptr(),
                out_entities.as_mut_ptr(),
                entities.len(),
            )
        },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        // SAFETY: the null pointer is rejected unread; the others are live local buffers.
        unsafe {
            acacia_entity_get_child_batch(
                entities.as_ptr(),
                std::ptr::null(),
                out_entities.as_mut_ptr(),
                entities.len(),
            )
        },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        // SAFETY: the null pointer is rejected unread; the others are live local buffers.
        unsafe {
            acacia_entity_get_child_batch(
                entities.as_ptr(),
                indices.as_ptr(),
                std::ptr::null_mut(),
                entities.len(),
            )
        },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        // SAFETY: the null pointer is rejected unread; the others are live local buffers.
        unsafe {
            acacia_entity_get_children_batch(
                std::ptr::null(),
                out_entities.as_mut_ptr(),
                out_counts.as_mut_ptr(),
                1,
                entities.len(),
            )
        },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        // SAFETY: the null pointer is rejected unread; the others are live local buffers.
        unsafe {
            acacia_entity_get_children_batch(
                entities.as_ptr(),
                std::ptr::null_mut(),
                out_counts.as_mut_ptr(),
                1,
                entities.len(),
            )
        },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        // SAFETY: the null pointer is rejected unread; the others are live local buffers.
        unsafe {
            acacia_entity_get_children_batch(
                entities.as_ptr(),
                out_entities.as_mut_ptr(),
                std::ptr::null_mut(),
                1,
                entities.len(),
            )
        },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        // SAFETY: each pointer is a live local buffer of the length passed with it.
        unsafe {
            acacia_entity_get_children_batch(
                entities.as_ptr(),
                out_entities.as_mut_ptr(),
                out_counts.as_mut_ptr(),
                0,
                entities.len(),
            )
        },
        StatusCode::InvalidArgument
    );
    assert_eq!(
        // SAFETY: null buffers with a zero length are empty and never read.
        unsafe { acacia_entity_get_parent_batch(std::ptr::null(), std::ptr::null_mut(), 0) },
        StatusCode::Ok
    );
    assert_eq!(
        // SAFETY: null buffers with a zero length are empty and never read.
        unsafe {
            acacia_entity_get_children_batch(
                std::ptr::null(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                0,
                0,
            )
        },
        StatusCode::Ok
    );
}
