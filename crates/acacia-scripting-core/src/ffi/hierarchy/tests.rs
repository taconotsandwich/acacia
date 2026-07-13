use super::*;

#[cfg(test)]
mod tests {
    use acacia_ecs::world::World;

    use super::*;
    use crate::ffi::entity::acacia_entity_create;
    use crate::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

    fn setup() -> World {
        clear_world_ptr();
        let mut world = World::new();
        world.register_component::<acacia_ecs::hierarchy::Parent>("Parent");
        world.register_component::<acacia_ecs::hierarchy::Children>("Children");
        world.register_component::<acacia_ecs::disable::Disabled>("Disabled");
        world.register_component::<acacia_ecs::disable::DisabledByParent>("DisabledByParent");
        world
    }

    #[test]
    fn set_and_get_parent() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let parent = acacia_entity_create();
        let child = acacia_entity_create();

        let status = acacia_entity_set_parent(child, parent);
        assert_eq!(status, StatusCode::Ok);

        let got = acacia_entity_get_parent(child);
        assert_eq!(got, parent);

        clear_world_ptr();
    }

    #[test]
    fn get_parent_no_parent_returns_zero() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let got = acacia_entity_get_parent(entity);
        assert_eq!(got, FfiEntity(0));

        clear_world_ptr();
    }

    #[test]
    fn get_parent_dead_entity_returns_zero() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        crate::ffi::entity::acacia_entity_destroy(entity);
        let got = acacia_entity_get_parent(entity);
        assert_eq!(got, FfiEntity(0));

        clear_world_ptr();
    }

    #[test]
    fn set_parent_dead_child_returns_entity_dead() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let parent = acacia_entity_create();
        let child = acacia_entity_create();
        crate::ffi::entity::acacia_entity_destroy(child);

        let status = acacia_entity_set_parent(child, parent);
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }

    #[test]
    fn set_parent_dead_parent_returns_entity_dead() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let parent = acacia_entity_create();
        let child = acacia_entity_create();
        crate::ffi::entity::acacia_entity_destroy(parent);

        let status = acacia_entity_set_parent(child, parent);
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }

    #[test]
    fn set_parent_self_returns_invalid_argument() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = acacia_entity_set_parent(entity, entity);
        assert_eq!(status, StatusCode::InvalidArgument);

        clear_world_ptr();
    }

    #[test]
    fn set_parent_cycle_returns_invalid_argument_without_mutation() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let root = acacia_entity_create();
        let middle = acacia_entity_create();
        let leaf = acacia_entity_create();
        assert_eq!(acacia_entity_set_parent(middle, root), StatusCode::Ok);
        assert_eq!(acacia_entity_set_parent(leaf, middle), StatusCode::Ok);

        assert_eq!(
            acacia_entity_set_parent(root, leaf),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_entity_get_parent(root), FfiEntity(0));
        assert_eq!(acacia_entity_get_parent(middle), root);
        assert_eq!(acacia_entity_get_parent(leaf), middle);

        clear_world_ptr();
    }

    #[test]
    fn remove_parent_success() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let parent = acacia_entity_create();
        let child = acacia_entity_create();
        acacia_entity_set_parent(child, parent);

        let status = acacia_entity_remove_parent(child);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_entity_get_parent(child), FfiEntity(0));

        clear_world_ptr();
    }

    #[test]
    fn remove_parent_no_parent_returns_ok() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let status = acacia_entity_remove_parent(entity);
        assert_eq!(status, StatusCode::Ok);

        clear_world_ptr();
    }

    #[test]
    fn remove_parent_dead_entity_returns_entity_dead() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        crate::ffi::entity::acacia_entity_destroy(entity);

        let status = acacia_entity_remove_parent(entity);
        assert_eq!(status, StatusCode::EntityDead);

        clear_world_ptr();
    }

    #[test]
    fn get_child_count_with_children() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let parent = acacia_entity_create();
        let child_a = acacia_entity_create();
        let child_b = acacia_entity_create();
        acacia_entity_set_parent(child_a, parent);
        acacia_entity_set_parent(child_b, parent);

        assert_eq!(acacia_entity_get_child_count(parent), 2);

        clear_world_ptr();
    }

    #[test]
    fn get_child_count_no_children_returns_zero() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        assert_eq!(acacia_entity_get_child_count(entity), 0);

        clear_world_ptr();
    }

    #[test]
    fn get_child_count_dead_entity_returns_zero() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        crate::ffi::entity::acacia_entity_destroy(entity);
        assert_eq!(acacia_entity_get_child_count(entity), 0);

        clear_world_ptr();
    }

    #[test]
    fn get_child_valid_index() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let parent = acacia_entity_create();
        let child_a = acacia_entity_create();
        let child_b = acacia_entity_create();
        acacia_entity_set_parent(child_a, parent);
        acacia_entity_set_parent(child_b, parent);

        assert_eq!(acacia_entity_get_child(parent, 0), child_a);
        assert_eq!(acacia_entity_get_child(parent, 1), child_b);

        clear_world_ptr();
    }

    #[test]
    fn get_child_out_of_range_returns_zero() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let parent = acacia_entity_create();
        let child = acacia_entity_create();
        acacia_entity_set_parent(child, parent);

        assert_eq!(acacia_entity_get_child(parent, 1), FfiEntity(0));
        assert_eq!(acacia_entity_get_child(parent, -1), FfiEntity(0));

        clear_world_ptr();
    }

    #[test]
    fn get_child_no_children_returns_zero() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        assert_eq!(acacia_entity_get_child(entity, 0), FfiEntity(0));

        clear_world_ptr();
    }

    #[test]
    fn set_parent_no_world_returns_internal_error() {
        clear_world_ptr();
        let status = acacia_entity_set_parent(FfiEntity(1), FfiEntity(2));
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn remove_parent_no_world_returns_internal_error() {
        clear_world_ptr();
        let status = acacia_entity_remove_parent(FfiEntity(1));
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn get_parent_no_world_returns_zero() {
        clear_world_ptr();
        assert_eq!(acacia_entity_get_parent(FfiEntity(1)), FfiEntity(0));
    }

    #[test]
    fn get_child_count_no_world_returns_zero() {
        clear_world_ptr();
        assert_eq!(acacia_entity_get_child_count(FfiEntity(1)), 0);
    }

    #[test]
    fn get_child_no_world_returns_zero() {
        clear_world_ptr();
        assert_eq!(acacia_entity_get_child(FfiEntity(1), 0), FfiEntity(0));
    }

    #[test]
    fn parent_batches_deferred_read_through_and_flush() {
        use crate::script_commands::{
            apply_core_commands, begin_script_overlay, end_script_overlay, enter_deferred,
            exit_deferred, take_commands,
        };

        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let parent = acacia_entity_create();
        let child = acacia_entity_create();
        let children = [child];
        let parents = [parent];
        let mut statuses = [StatusCode::InternalError];

        enter_deferred();
        begin_script_overlay();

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
        let status = unsafe {
            acacia_entity_get_parent_batch(
                children.as_ptr(),
                parent_out.as_mut_ptr(),
                children.len(),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(parent_out, [parent]);
        assert!(world
            .get_component::<acacia_ecs::hierarchy::Parent>(acacia_core::Entity::from(child))
            .is_none());

        end_script_overlay();
        exit_deferred();
        let commands = take_commands();
        apply_core_commands(&mut world, commands);

        assert_eq!(
            parent_of(&world, child),
            Some(acacia_core::Entity::from(parent))
        );
        clear_world_ptr();
    }

    #[test]
    fn set_parent_batch_reports_partial_failures() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let parent = acacia_entity_create();
        let child = acacia_entity_create();
        let dead_parent = acacia_entity_create();
        crate::ffi::entity::acacia_entity_destroy(dead_parent);

        let children = [child, parent, child];
        let parents = [parent, parent, dead_parent];
        let mut statuses = [StatusCode::Ok; 3];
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

        clear_world_ptr();
    }

    #[test]
    fn deferred_set_parent_batch_rejects_pending_cycle() {
        use crate::script_commands::{
            apply_core_commands, begin_script_overlay, end_script_overlay, enter_deferred,
            exit_deferred, take_commands,
        };

        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let first = acacia_entity_create();
        let second = acacia_entity_create();
        let children = [second, first];
        let parents = [first, second];
        let mut statuses = [StatusCode::InternalError; 2];

        enter_deferred();
        begin_script_overlay();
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
        apply_core_commands(&mut world, commands);

        assert_eq!(
            parent_of(&world, second),
            Some(acacia_core::Entity::from(first))
        );
        assert!(parent_of(&world, first).is_none());
        clear_world_ptr();
    }

    #[test]
    fn remove_parent_batch_reports_statuses() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let parent = acacia_entity_create();
        let child_a = acacia_entity_create();
        let child_b = acacia_entity_create();
        acacia_entity_set_parent(child_a, parent);
        acacia_entity_set_parent(child_b, parent);

        let children = [child_a, child_b];
        let mut statuses = [StatusCode::InternalError; 2];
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
        let status = unsafe {
            acacia_entity_get_parent_batch(children.as_ptr(), parents.as_mut_ptr(), children.len())
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(parents, [FfiEntity(0), FfiEntity(0)]);

        clear_world_ptr();
    }

    #[test]
    fn child_lookup_batches_return_counts_and_indexed_children() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let parent = acacia_entity_create();
        let empty = acacia_entity_create();
        let child_a = acacia_entity_create();
        let child_b = acacia_entity_create();
        acacia_entity_set_parent(child_a, parent);
        acacia_entity_set_parent(child_b, parent);

        let count_entities = [parent, empty];
        let mut counts = [-1; 2];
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

        clear_world_ptr();
    }

    #[test]
    fn children_batch_enumerates_fixed_stride_slots() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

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

        clear_world_ptr();
    }

    #[test]
    fn children_batch_truncates_to_stride_capacity() {
        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let parent = acacia_entity_create();
        let child_a = acacia_entity_create();
        let child_b = acacia_entity_create();
        acacia_entity_set_parent(child_a, parent);
        acacia_entity_set_parent(child_b, parent);

        let parents = [parent];
        let mut children = [FfiEntity(0); 1];
        let mut counts = [-1; 1];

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

        clear_world_ptr();
    }

    #[test]
    fn children_batch_no_world_returns_internal_error() {
        clear_world_ptr();
        let parent = FfiEntity(1);
        let mut children = [FfiEntity(u64::MAX); 2];
        let mut counts = [-1; 1];

        let status = unsafe {
            acacia_entity_get_children_batch(
                &parent,
                children.as_mut_ptr(),
                counts.as_mut_ptr(),
                2,
                1,
            )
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
            unsafe {
                acacia_entity_get_parent_batch(
                    entities.as_ptr(),
                    std::ptr::null_mut(),
                    entities.len(),
                )
            },
            StatusCode::InvalidArgument
        );
        assert_eq!(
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
            unsafe { acacia_entity_get_parent_batch(std::ptr::null(), std::ptr::null_mut(), 0) },
            StatusCode::Ok
        );
        assert_eq!(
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

    #[test]
    fn deferred_parent_reads_pending_set_and_remove() {
        use crate::script_commands::{
            begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, take_commands,
        };

        let mut world = setup();
        set_world_ptr(&mut world as *mut World);

        let parent = acacia_entity_create();
        let child = acacia_entity_create();

        enter_deferred();
        begin_script_overlay();

        assert_eq!(acacia_entity_set_parent(child, parent), StatusCode::Ok);
        assert_eq!(acacia_entity_get_parent(child), parent);
        assert!(world
            .get_component::<acacia_ecs::hierarchy::Parent>(acacia_core::Entity::from(child))
            .is_none());

        assert_eq!(acacia_entity_remove_parent(child), StatusCode::Ok);
        assert_eq!(acacia_entity_get_parent(child), FfiEntity(0));

        end_script_overlay();
        exit_deferred();
        let _ = take_commands();
        clear_world_ptr();
    }

    // A test-local marker mirroring NodeDimension's wire codes, read back by an
    // installed dimension-lookup hook (avoids a dependency cycle on acacia-node).
    #[derive(Clone, Copy)]
    struct TestDim(u8);
    impl acacia_ecs::Component for TestDim {
        fn name() -> &'static str {
            "TestDimHierarchy"
        }
    }

    fn setup_marked() -> World {
        let mut world = setup();
        world.register_component::<TestDim>("TestDimHierarchy");
        crate::node_guard::install_dimension_lookup(|world, entity| {
            if !world.is_alive(entity) {
                return None;
            }
            world.get_component::<TestDim>(entity).map(|d| d.0)
        });
        world
    }

    fn spawn_dim(world: &mut World, dim: u8) -> FfiEntity {
        let e = world.spawn();
        world.add_component(e, TestDim(dim));
        FfiEntity::from(e)
    }

    fn parent_of(world: &World, child: FfiEntity) -> Option<acacia_core::Entity> {
        world
            .get_component::<acacia_ecs::hierarchy::Parent>(acacia_core::Entity::from(child))
            .map(|p| p.0)
    }

    /// Immediate set_parent: a 3D child under a 2D parent is rejected with
    /// DimensionMismatch and no edge is wired.
    #[test]
    fn immediate_set_parent_mismatched_dimensions_rejected() {
        let mut world = setup_marked();
        set_world_ptr(&mut world as *mut World);

        let parent = spawn_dim(&mut world, crate::node_guard::DIMENSION_2D);
        let child = spawn_dim(&mut world, crate::node_guard::DIMENSION_3D);

        assert_eq!(
            acacia_entity_set_parent(child, parent),
            StatusCode::DimensionMismatch
        );
        clear_world_ptr();
        assert!(parent_of(&world, child).is_none(), "no edge must be wired");
    }

    /// Immediate set_parent: a dimensional child under a general parent is
    /// rejected (general parents accept only general children).
    #[test]
    fn immediate_set_parent_dimensional_under_general_rejected() {
        let mut world = setup_marked();
        set_world_ptr(&mut world as *mut World);

        let parent = spawn_dim(&mut world, crate::node_guard::DIMENSION_GENERAL);
        let child = spawn_dim(&mut world, crate::node_guard::DIMENSION_3D);

        assert_eq!(
            acacia_entity_set_parent(child, parent),
            StatusCode::DimensionMismatch
        );
        clear_world_ptr();
        assert!(parent_of(&world, child).is_none());
    }

    /// Immediate set_parent happy paths: same-dimension, and general-under-3D.
    #[test]
    fn immediate_set_parent_valid_edges_allowed() {
        let mut world = setup_marked();
        set_world_ptr(&mut world as *mut World);

        let d3_parent = spawn_dim(&mut world, crate::node_guard::DIMENSION_3D);
        let d3_child = spawn_dim(&mut world, crate::node_guard::DIMENSION_3D);
        assert_eq!(
            acacia_entity_set_parent(d3_child, d3_parent),
            StatusCode::Ok
        );

        let general_child = spawn_dim(&mut world, crate::node_guard::DIMENSION_GENERAL);
        assert_eq!(
            acacia_entity_set_parent(general_child, d3_parent),
            StatusCode::Ok
        );

        clear_world_ptr();
        assert_eq!(
            parent_of(&world, d3_child),
            Some(acacia_core::Entity::from(d3_parent))
        );
        assert_eq!(
            parent_of(&world, general_child),
            Some(acacia_core::Entity::from(d3_parent))
        );
    }

    /// Deferred set_parent rejects a mismatched edge up front and enqueues nothing.
    #[test]
    fn deferred_set_parent_mismatched_dimensions_rejected() {
        use crate::script_commands::{
            begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, take_commands,
        };

        let mut world = setup_marked();
        set_world_ptr(&mut world as *mut World);

        let parent = spawn_dim(&mut world, crate::node_guard::DIMENSION_2D);
        let child = spawn_dim(&mut world, crate::node_guard::DIMENSION_3D);

        enter_deferred();
        begin_script_overlay();

        assert_eq!(
            acacia_entity_set_parent(child, parent),
            StatusCode::DimensionMismatch
        );
        assert_eq!(
            acacia_entity_get_parent(child),
            FfiEntity(0),
            "no overlay parent recorded for a rejected edge"
        );

        end_script_overlay();
        exit_deferred();
        assert!(
            take_commands().is_empty(),
            "a rejected deferred set_parent must not enqueue"
        );
        clear_world_ptr();
    }
}
