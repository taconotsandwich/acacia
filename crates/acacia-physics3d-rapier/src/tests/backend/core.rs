use acacia_core::engine::EntityBits;

    fn make_dynamic_body() -> RigidBody {
        RigidBodyBuilder::dynamic().build()
    }

    fn make_static_body() -> RigidBody {
        RigidBodyBuilder::fixed().build()
    }

    fn make_ball_collider(radius: f32) -> Collider {
        ColliderBuilder::ball(radius).build()
    }

    #[test]
    fn new_world_is_empty() {
        let world = RapierBackend3D::new();
        assert_eq!(world.body_count(), 0);
        assert_eq!(world.collider_count(), 0);
    }

    #[test]
    fn insert_body_creates_mapping() {
        let mut world = RapierBackend3D::new();
        let entity = Entity::new(1, 1);
        let body = make_dynamic_body();
        let handle = world.insert_body(entity, body);
        assert_eq!(world.body_count(), 1);
        assert_eq!(world.lookup_body(entity), Some(handle));
        assert_eq!(world.lookup_entity_by_body(handle), Some(entity));
    }

    #[test]
    fn insert_collider_creates_mapping() {
        let mut world = RapierBackend3D::new();
        let body_entity = Entity::new(1, 1);
        let collider_entity = Entity::new(2, 1);
        let body_handle = world.insert_body(body_entity, make_dynamic_body());
        let collider_handle =
            world.insert_collider(collider_entity, make_ball_collider(1.0), body_handle);
        assert_eq!(world.collider_count(), 1);
        assert_eq!(
            world.lookup_collider(collider_entity),
            Some(collider_handle)
        );
        assert_eq!(
            world.lookup_entity_by_collider(collider_handle),
            Some(collider_entity)
        );
    }

    #[test]
    fn insert_standalone_collider() {
        let mut world = RapierBackend3D::new();
        let entity = Entity::new(1, 1);
        let handle = world.insert_collider_standalone(entity, make_ball_collider(2.0));
        assert_eq!(world.collider_count(), 1);
        assert_eq!(world.lookup_collider(entity), Some(handle));
    }

    #[test]
    fn remove_body_cleans_up_mappings() {
        let mut world = RapierBackend3D::new();
        let body_entity = Entity::new(1, 1);
        let collider_entity = Entity::new(2, 1);
        let body_handle = world.insert_body(body_entity, make_dynamic_body());
        world.insert_collider(collider_entity, make_ball_collider(1.0), body_handle);

        world.remove_body(body_entity);
        assert_eq!(world.body_count(), 0);
        assert_eq!(world.collider_count(), 0);
        assert!(world.lookup_body(body_entity).is_none());
        assert!(world.lookup_collider(collider_entity).is_none());
    }

    #[test]
    fn remove_collider_only() {
        let mut world = RapierBackend3D::new();
        let body_entity = Entity::new(1, 1);
        let collider_entity = Entity::new(2, 1);
        let body_handle = world.insert_body(body_entity, make_dynamic_body());
        world.insert_collider(collider_entity, make_ball_collider(1.0), body_handle);

        world.remove_collider(collider_entity);
        assert_eq!(world.body_count(), 1);
        assert_eq!(world.collider_count(), 0);
        assert!(world.lookup_body(body_entity).is_some());
    }

    #[test]
    fn remove_nonexistent_body_is_noop() {
        let mut world = RapierBackend3D::new();
        let entity = Entity::new(99, 1);
        world.remove_body(entity);
        assert_eq!(world.body_count(), 0);
    }

    #[test]
    fn remove_nonexistent_collider_is_noop() {
        let mut world = RapierBackend3D::new();
        let entity = Entity::new(99, 1);
        world.remove_collider(entity);
        assert_eq!(world.collider_count(), 0);
    }

    #[test]
    fn get_body_by_entity() {
        let mut world = RapierBackend3D::new();
        let entity = Entity::new(1, 1);
        world.insert_body(entity, make_dynamic_body());
        assert!(world.body(entity).is_some());
        assert!(world.body(Entity::new(99, 1)).is_none());
    }

    #[test]
    fn get_body_mut_by_entity() {
        let mut world = RapierBackend3D::new();
        let entity = Entity::new(1, 1);
        world.insert_body(entity, make_dynamic_body());
        let body = world.body_mut(entity).unwrap();
        body.set_gravity_scale(0.5, true);
        assert_eq!(world.body(entity).unwrap().gravity_scale(), 0.5);
    }

    #[test]
    fn multiple_bodies_coexist() {
        let mut world = RapierBackend3D::new();
        let e1 = Entity::new(1, 1);
        let e2 = Entity::new(2, 1);
        let e3 = Entity::new(3, 1);
        world.insert_body(e1, make_dynamic_body());
        world.insert_body(e2, make_static_body());
        world.insert_body(e3, make_dynamic_body());
        assert_eq!(world.body_count(), 3);

        world.remove_body(e2);
        assert_eq!(world.body_count(), 2);
        assert!(world.lookup_body(e1).is_some());
        assert!(world.lookup_body(e2).is_none());
        assert!(world.lookup_body(e3).is_some());
    }

    #[test]
    fn multiple_colliders_on_one_body() {
        let mut world = RapierBackend3D::new();
        let body_entity = Entity::new(1, 1);
        let c1_entity = Entity::new(2, 1);
        let c2_entity = Entity::new(3, 1);
        let body_handle = world.insert_body(body_entity, make_dynamic_body());
        world.insert_collider(c1_entity, make_ball_collider(1.0), body_handle);
        world.insert_collider(c2_entity, make_ball_collider(0.5), body_handle);
        assert_eq!(world.collider_count(), 2);

        world.remove_body(body_entity);
        assert_eq!(world.collider_count(), 0);
    }

    #[test]
    fn lookup_missing_entities_return_none() {
        let world = RapierBackend3D::new();
        let entity = Entity::new(1, 1);
        assert!(world.lookup_body(entity).is_none());
        assert!(world.lookup_collider(entity).is_none());
    }

    #[test]
    fn default_is_same_as_new() {
        let world = RapierBackend3D::default();
        assert_eq!(world.body_count(), 0);
        assert_eq!(world.collider_count(), 0);
    }

    fn zero_gravity() -> Vector {
        Vector::new(0.0, 0.0, 0.0)
    }

    fn step_world(world: &mut RapierBackend3D, steps: u32) {
        let g = zero_gravity();
        world.core.integration_parameters.dt = 1.0 / 60.0;
        for _ in 0..steps {
            world.step_simulation(&g);
        }
    }

    fn make_overlapping_world() -> (RapierBackend3D, Entity, Entity) {
        let mut world = RapierBackend3D::new();
        let ea = Entity::new(1, 1);
        let eb = Entity::new(2, 1);

        let body_a = RigidBodyBuilder::dynamic()
            .translation(Vector::new(0.0, 0.0, 0.0))
            .gravity_scale(0.0)
            .build();
        let body_b = RigidBodyBuilder::fixed()
            .translation(Vector::new(0.9, 0.0, 0.0))
            .build();

        let ha = world.insert_body(ea, body_a);
        let hb = world.insert_body(eb, body_b);

        let ca = ColliderBuilder::ball(1.0).restitution(0.0).build();
        let cb = ColliderBuilder::ball(1.0).restitution(0.0).build();
        world.insert_collider(ea, ca, ha);
        world.insert_collider(eb, cb, hb);

        (world, ea, eb)
    }
