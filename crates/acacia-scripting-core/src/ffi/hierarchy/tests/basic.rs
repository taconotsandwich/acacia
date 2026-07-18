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

