    use acacia_physics3d::ColliderShape3D;
    use acacia_physics3d::queries::{PhysicsQueryFilter3D, QueryTriggerMode3D};
    use acacia_core::Vector3;

    fn make_query_world() -> (RapierBackend3D, Entity) {
        let mut world = RapierBackend3D::new();
        let entity = Entity::new(42, 1);

        let body = RigidBodyBuilder::fixed()
            .translation(Vector::new(0.0, 0.0, 10.0))
            .build();
        let body_handle = world.insert_body(entity, body);
        let collider = ColliderBuilder::ball(1.0).build();
        world.insert_collider(entity, collider, body_handle);

        step_world(&mut world, 1);
        (world, entity)
    }

    #[test]
    fn center_of_mass_returns_world_space_position() {
        let mut world = RapierBackend3D::new();
        let entity = Entity::new(11, 1);
        let body_handle = world.insert_body(
            entity,
            RigidBodyBuilder::dynamic()
                .translation(Vector::new(2.0, 3.0, 4.0))
                .build(),
        );
        world.insert_collider(entity, ColliderBuilder::ball(1.0).build(), body_handle);

        assert_eq!(world.center_of_mass(entity), Some(Vector3::new(2.0, 3.0, 4.0)));
    }

    #[test]
    fn raycast_hit_returns_entity() {
        let (world, entity) = make_query_world();
        let hit = world.raycast(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(0.0, 0.0, 1.0),
            100.0,
            PhysicsQueryFilter3D::default(),
        );
        assert!(hit.is_some(), "expected a raycast hit");
        let hit = hit.unwrap();
        assert_eq!(hit.entity, entity);
        assert!(
            hit.distance > 0.0 && hit.distance < 100.0,
            "distance was {}",
            hit.distance
        );
    }

    #[test]
    fn raycast_miss_returns_none() {
        let (world, _) = make_query_world();
        let hit = world.raycast(
            Vector3::new(0.0, 100.0, 0.0),
            Vector3::new(1.0, 0.0, 0.0),
            100.0,
            PhysicsQueryFilter3D::default(),
        );
        assert!(
            hit.is_none(),
            "expected no hit for ray aimed away from body"
        );
    }

    #[test]
    fn raycast_returns_closer_hit_first() {
        let mut world = RapierBackend3D::new();
        let e_near = Entity::new(10, 1);
        let e_far = Entity::new(11, 1);

        let near_body = RigidBodyBuilder::fixed()
            .translation(Vector::new(0.0, 0.0, 5.0))
            .build();
        let far_body = RigidBodyBuilder::fixed()
            .translation(Vector::new(0.0, 0.0, 15.0))
            .build();
        let near_handle = world.insert_body(e_near, near_body);
        let far_handle = world.insert_body(e_far, far_body);
        world.insert_collider(e_near, ColliderBuilder::ball(0.5).build(), near_handle);
        world.insert_collider(e_far, ColliderBuilder::ball(0.5).build(), far_handle);

        step_world(&mut world, 1);

        let hit = world.raycast(Vector3::ZERO, Vector3::UNIT_Z, 100.0, PhysicsQueryFilter3D::default());
        assert!(hit.is_some());
        let hit = hit.unwrap();
        assert_eq!(hit.entity, e_near, "first hit should be the closer body");
    }

    #[test]
    fn raycast_all_returns_multiple_hits() {
        let mut world = RapierBackend3D::new();
        let e1 = Entity::new(10, 1);
        let e2 = Entity::new(11, 1);

        let body1 = RigidBodyBuilder::fixed()
            .translation(Vector::new(0.0, 0.0, 5.0))
            .build();
        let body2 = RigidBodyBuilder::fixed()
            .translation(Vector::new(0.0, 0.0, 15.0))
            .build();
        let h1 = world.insert_body(e1, body1);
        let h2 = world.insert_body(e2, body2);
        world.insert_collider(e1, ColliderBuilder::ball(0.5).build(), h1);
        world.insert_collider(e2, ColliderBuilder::ball(0.5).build(), h2);

        step_world(&mut world, 1);

        let hits = world.raycast_all(Vector3::ZERO, Vector3::UNIT_Z, 100.0, PhysicsQueryFilter3D::default());
        assert_eq!(hits.len(), 2, "expected two hits, got {}", hits.len());
        assert!(
            hits[0].distance <= hits[1].distance,
            "hits should be sorted by distance"
        );
    }

    #[test]
    fn raycast_query_trigger_modes_filter_sensors() {
        let mut world = RapierBackend3D::new();
        let sensor_entity = Entity::new(20, 1);
        let solid_entity = Entity::new(21, 1);

        let sensor_body = RigidBodyBuilder::fixed()
            .translation(Vector::new(0.0, 0.0, 5.0))
            .build();
        let solid_body = RigidBodyBuilder::fixed()
            .translation(Vector::new(0.0, 0.0, 10.0))
            .build();
        let sensor_handle = world.insert_body(sensor_entity, sensor_body);
        let solid_handle = world.insert_body(solid_entity, solid_body);

        world.insert_collider(
            sensor_entity,
            ColliderBuilder::ball(0.5).sensor(true).build(),
            sensor_handle,
        );
        world.insert_collider(
            solid_entity,
            ColliderBuilder::ball(0.5).build(),
            solid_handle,
        );

        step_world(&mut world, 1);

        let trigger_only = world
            .raycast(
                Vector3::ZERO,
                Vector3::UNIT_Z,
                100.0,
                PhysicsQueryFilter3D {
                    trigger_mode: QueryTriggerMode3D::Only,
                    ..PhysicsQueryFilter3D::default()
                },
            )
            .expect("expected sensor hit");
        assert_eq!(trigger_only.entity, sensor_entity);

        let trigger_ignored = world
            .raycast(
                Vector3::ZERO,
                Vector3::UNIT_Z,
                100.0,
                PhysicsQueryFilter3D {
                    trigger_mode: QueryTriggerMode3D::Ignore,
                    ..PhysicsQueryFilter3D::default()
                },
            )
            .expect("expected solid hit");
        assert_eq!(trigger_ignored.entity, solid_entity);
    }

    #[test]
    fn raycast_query_ignore_entity_skips_ignored_body() {
        let mut world = RapierBackend3D::new();
        let near_entity = Entity::new(22, 1);
        let far_entity = Entity::new(23, 1);

        let near_body = RigidBodyBuilder::fixed()
            .translation(Vector::new(0.0, 0.0, 5.0))
            .build();
        let far_body = RigidBodyBuilder::fixed()
            .translation(Vector::new(0.0, 0.0, 10.0))
            .build();
        let near_handle = world.insert_body(near_entity, near_body);
        let far_handle = world.insert_body(far_entity, far_body);
        world.insert_collider(near_entity, ColliderBuilder::ball(0.5).build(), near_handle);
        world.insert_collider(far_entity, ColliderBuilder::ball(0.5).build(), far_handle);
        step_world(&mut world, 1);

        let hit = world
            .raycast(
                Vector3::ZERO,
                Vector3::UNIT_Z,
                100.0,
                PhysicsQueryFilter3D {
                    ignore: Some(near_entity),
                    ..PhysicsQueryFilter3D::default()
                },
            )
            .expect("expected far body hit after ignoring near body");

        assert_eq!(hit.entity, far_entity);
    }

    #[test]
    fn raycast_query_hit_backfaces_controls_trimesh_backfaces() {
        let mut world = RapierBackend3D::new();
        let entity = Entity::new(24, 1);
        let body = RigidBodyBuilder::fixed().build();
        let body_handle = world.insert_body(entity, body);
        let collider = ColliderBuilder::trimesh(
            vec![
                Vector::new(-1.0, -1.0, 5.0),
                Vector::new(1.0, -1.0, 5.0),
                Vector::new(0.0, 1.0, 5.0),
            ],
            vec![[0, 1, 2]],
        )
        .expect("valid test triangle mesh")
        .build();
        world.insert_collider(entity, collider, body_handle);
        step_world(&mut world, 1);

        let backface_filtered = world.raycast(
            Vector3::ZERO,
            Vector3::UNIT_Z,
            100.0,
            PhysicsQueryFilter3D {
                hit_backfaces: false,
                ..PhysicsQueryFilter3D::default()
            },
        );
        let backface_included = world.raycast(
            Vector3::ZERO,
            Vector3::UNIT_Z,
            100.0,
            PhysicsQueryFilter3D {
                hit_backfaces: true,
                ..PhysicsQueryFilter3D::default()
            },
        );

        assert!(
            backface_filtered.is_none(),
            "ray from the triangle back side should be filtered"
        );
        assert_eq!(backface_included.unwrap().entity, entity);
    }

    #[test]
    fn shapecast_hit_returns_entity() {
        let (world, entity) = make_query_world();
        let shape = ColliderShape3D::Sphere { radius: 0.5 };
        let hit = world.shape_cast(
            &shape,
            Vector3::ZERO,
            Quaternion::IDENTITY,
            Vector3::UNIT_Z,
            100.0,
            PhysicsQueryFilter3D::default(),
        );
        assert!(hit.is_some(), "expected a shapecast hit");
        assert_eq!(hit.unwrap().entity, entity);
    }

    #[test]
    fn shapecast_computes_hit_point_and_distance() {
        let (world, entity) = make_query_world();
        let shape = ColliderShape3D::Sphere { radius: 0.5 };
        let hit = world
            .shape_cast(
                &shape,
                Vector3::ZERO,
                Quaternion::IDENTITY,
                Vector3::UNIT_Z,
                100.0,
                PhysicsQueryFilter3D::default(),
            )
            .expect("expected a shapecast hit");
        assert_eq!(hit.entity, entity);
        assert!(
            (hit.distance - 8.5).abs() < 1e-4,
            "expected distance 8.5, got {}",
            hit.distance
        );
        assert!(
            (hit.point - Vector3::new(0.0, 0.0, 8.5)).length() < 1e-4,
            "expected hit point (0, 0, 8.5), got {:?}",
            hit.point
        );
    }

    #[test]
    fn trait_overlap_sphere_query_returns_hits() {
        let (world, entity) = make_query_world();
        let hits = PhysicsBackend3D::overlap_sphere(
            &world,
            Vector3::new(0.0, 0.0, 10.0),
            0.5,
            PhysicsQueryFilter3D::default(),
        );
        assert!(
            hits.iter().any(|hit| hit.entity == entity),
            "expected PhysicsBackend3D::overlap_sphere to return the overlapping entity"
        );
    }

    #[test]
    fn overlap_sphere_finds_body() {
        let (world, entity) = make_query_world();
        let hits = world.overlap_sphere(Vector3::new(0.0, 0.0, 10.0), 0.5, PhysicsQueryFilter3D::default());
        assert!(!hits.is_empty(), "expected overlap hit at body center");
        assert!(hits.iter().any(|h| h.entity == entity));
    }

    #[test]
    fn overlap_sphere_misses_distant_body() {
        let (world, _) = make_query_world();
        let hits = world.overlap_sphere(
            Vector3::new(100.0, 100.0, 100.0),
            0.1,
            PhysicsQueryFilter3D::default(),
        );
        assert!(hits.is_empty(), "expected no overlap hit far from any body");
    }

    #[test]
    fn overlap_query_trigger_modes_filter_sensors() {
        let mut world = RapierBackend3D::new();
        let sensor_entity = Entity::new(25, 1);
        let solid_entity = Entity::new(26, 1);

        let sensor_handle = world.insert_body(sensor_entity, RigidBodyBuilder::fixed().build());
        let solid_handle = world.insert_body(solid_entity, RigidBodyBuilder::fixed().build());
        world.insert_collider(
            sensor_entity,
            ColliderBuilder::ball(0.5).sensor(true).build(),
            sensor_handle,
        );
        world.insert_collider(
            solid_entity,
            ColliderBuilder::ball(0.5).build(),
            solid_handle,
        );
        step_world(&mut world, 1);

        let triggers = world.overlap_sphere(
            Vector3::ZERO,
            1.0,
            PhysicsQueryFilter3D {
                trigger_mode: QueryTriggerMode3D::Only,
                ..PhysicsQueryFilter3D::default()
            },
        );
        assert_eq!(triggers.len(), 1);
        assert_eq!(triggers[0].entity, sensor_entity);

        let solids = world.overlap_sphere(
            Vector3::ZERO,
            1.0,
            PhysicsQueryFilter3D {
                trigger_mode: QueryTriggerMode3D::Ignore,
                ..PhysicsQueryFilter3D::default()
            },
        );
        assert_eq!(solids.len(), 1);
        assert_eq!(solids[0].entity, solid_entity);
    }

    #[test]
    fn overlap_query_ignore_entity_skips_ignored_body() {
        let mut world = RapierBackend3D::new();
        let ignored = Entity::new(27, 1);
        let included = Entity::new(28, 1);

        let ignored_handle = world.insert_body(ignored, RigidBodyBuilder::fixed().build());
        let included_handle = world.insert_body(included, RigidBodyBuilder::fixed().build());
        world.insert_collider(ignored, ColliderBuilder::ball(0.5).build(), ignored_handle);
        world.insert_collider(
            included,
            ColliderBuilder::ball(0.5).build(),
            included_handle,
        );
        step_world(&mut world, 1);

        let hits = world.overlap_sphere(
            Vector3::ZERO,
            1.0,
            PhysicsQueryFilter3D {
                ignore: Some(ignored),
                ..PhysicsQueryFilter3D::default()
            },
        );

        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].entity, included);
    }

    #[test]
    fn overlap_box_finds_body() {
        let (world, entity) = make_query_world();
        let hits = world.overlap_box(
            Vector3::new(0.0, 0.0, 10.0),
            Vector3::splat(2.0),
            acacia_core::Quaternion::IDENTITY,
            PhysicsQueryFilter3D::default(),
        );
        assert!(!hits.is_empty(), "expected overlap hit");
        assert!(hits.iter().any(|h| h.entity == entity));
    }

    #[test]
    fn overlap_box_query_uses_rotation() {
        let mut world = RapierBackend3D::new();
        let entity = Entity::new(50, 1);
        let body = RigidBodyBuilder::fixed()
            .translation(Vector::new(1.0, 1.0, 0.0))
            .build();
        let body_handle = world.insert_body(entity, body);
        world.insert_collider(entity, ColliderBuilder::ball(0.05).build(), body_handle);
        step_world(&mut world, 1);

        let query = PhysicsQueryFilter3D::default();
        let unrotated =
            world.overlap_box(Vector3::ZERO, Vector3::new(1.5, 0.2, 0.2), Quaternion::IDENTITY, query);
        assert!(unrotated.is_empty(), "unrotated narrow box should miss");

        let rotated = world.overlap_box(
            Vector3::ZERO,
            Vector3::new(1.5, 0.2, 0.2),
            Quaternion::create_from_axis_angle(Vector3::UNIT_Z, std::f32::consts::FRAC_PI_4),
            query,
        );
        assert!(
            rotated.iter().any(|h| h.entity == entity),
            "rotated narrow box should hit the diagonal body"
        );
    }

    #[test]
    fn overlap_capsule_query_returns_all_rotated_hits() {
        let mut world = RapierBackend3D::new();
        let left = Entity::new(60, 1);
        let right = Entity::new(61, 1);

        let left_body = RigidBodyBuilder::fixed()
            .translation(Vector::new(-1.0, 0.0, 0.0))
            .build();
        let right_body = RigidBodyBuilder::fixed()
            .translation(Vector::new(1.0, 0.0, 0.0))
            .build();
        let left_handle = world.insert_body(left, left_body);
        let right_handle = world.insert_body(right, right_body);
        world.insert_collider(left, ColliderBuilder::ball(0.1).build(), left_handle);
        world.insert_collider(right, ColliderBuilder::ball(0.1).build(), right_handle);

        step_world(&mut world, 1);

        let hits = world.overlap_capsule(
            Vector3::ZERO,
            1.25,
            0.2,
            Quaternion::create_from_axis_angle(Vector3::UNIT_Z, std::f32::consts::FRAC_PI_2),
            PhysicsQueryFilter3D::default(),
        );
        assert!(hits.iter().any(|h| h.entity == left));
        assert!(hits.iter().any(|h| h.entity == right));
    }

    #[test]
    fn point_inside_finds_body() {
        let (world, entity) = make_query_world();
        let hits = world.point_inside(Vector3::new(0.0, 0.0, 10.0), PhysicsQueryFilter3D::default());
        assert!(!hits.is_empty(), "expected point-inside hit at body center");
        assert!(hits.iter().any(|h| h.entity == entity));
    }

    #[test]
    fn point_inside_misses_outside() {
        let (world, _) = make_query_world();
        let hits = world.point_inside(Vector3::new(50.0, 50.0, 50.0), PhysicsQueryFilter3D::default());
        assert!(
            hits.is_empty(),
            "expected no hit for point far from any body"
        );
    }

    #[test]
    fn point_inside_honors_trigger_mode_and_ignore_entity() {
        let mut world = RapierBackend3D::new();
        let sensor_entity = Entity::new(70, 1);
        let solid_entity = Entity::new(71, 1);

        let sensor_handle = world.insert_body(sensor_entity, RigidBodyBuilder::fixed().build());
        let solid_handle = world.insert_body(solid_entity, RigidBodyBuilder::fixed().build());
        world.insert_collider(
            sensor_entity,
            ColliderBuilder::ball(1.0).sensor(true).build(),
            sensor_handle,
        );
        world.insert_collider(
            solid_entity,
            ColliderBuilder::ball(1.0).build(),
            solid_handle,
        );
        step_world(&mut world, 1);

        let triggers = world.point_inside(
            Vector3::ZERO,
            PhysicsQueryFilter3D {
                trigger_mode: QueryTriggerMode3D::Only,
                ..PhysicsQueryFilter3D::default()
            },
        );
        assert_eq!(triggers.len(), 1);
        assert_eq!(triggers[0].entity, sensor_entity);

        let solids = world.point_inside(
            Vector3::ZERO,
            PhysicsQueryFilter3D {
                trigger_mode: QueryTriggerMode3D::Ignore,
                ..PhysicsQueryFilter3D::default()
            },
        );
        assert_eq!(solids.len(), 1);
        assert_eq!(solids[0].entity, solid_entity);

        let filtered = world.point_inside(
            Vector3::ZERO,
            PhysicsQueryFilter3D {
                ignore: Some(solid_entity),
                ..PhysicsQueryFilter3D::default()
            },
        );
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].entity, sensor_entity);
    }

    #[test]
    fn depenetration_honors_trigger_mode_and_ignore_entity() {
        let mut world = RapierBackend3D::new();
        let sensor_entity = Entity::new(72, 1);
        let sensor_handle = world.insert_body(sensor_entity, RigidBodyBuilder::fixed().build());
        world.insert_collider(
            sensor_entity,
            ColliderBuilder::ball(1.0).sensor(true).build(),
            sensor_handle,
        );
        step_world(&mut world, 1);

        let shape = ColliderShape3D::Sphere { radius: 0.5 };
        let origin = Vector3::new(0.5, 0.0, 0.0);

        let ignored_sensor = world.depenetration(
            &shape,
            origin,
            Quaternion::IDENTITY,
            0.01,
            PhysicsQueryFilter3D {
                trigger_mode: QueryTriggerMode3D::Ignore,
                ..PhysicsQueryFilter3D::default()
            },
        );
        assert_eq!(ignored_sensor, Vector3::ZERO);

        let ignored_entity = world.depenetration(
            &shape,
            origin,
            Quaternion::IDENTITY,
            0.01,
            PhysicsQueryFilter3D {
                ignore: Some(sensor_entity),
                ..PhysicsQueryFilter3D::default()
            },
        );
        assert_eq!(ignored_entity, Vector3::ZERO);

        let collided = world.depenetration(
            &shape,
            origin,
            Quaternion::IDENTITY,
            0.01,
            PhysicsQueryFilter3D::default(),
        );
        assert_ne!(collided, Vector3::ZERO);
    }

    #[test]
    fn physics_world_3d_cast_and_check_query_twins() {
        let mut backend = RapierBackend3D::new();
        let target = Entity::new(80, 1);
        let handle = backend.insert_body(
            target,
            RigidBodyBuilder::fixed()
                .translation(Vector::new(0.0, 0.0, 5.0))
                .build(),
        );
        backend.insert_collider(target, ColliderBuilder::cuboid(1.0, 1.0, 1.0).build(), handle);
        step_world(&mut backend, 1);

        let world = acacia_physics3d::PhysicsWorld3D::from_backend(Box::new(backend));
        let filter = PhysicsQueryFilter3D::default();

        let sphere_hit = world
            .sphere_cast(Vector3::ZERO, 0.5, Vector3::UNIT_Z, 10.0, filter)
            .expect("sphere_cast should hit target");
        assert_eq!(sphere_hit.entity, target);

        let box_hit = world
            .box_cast(Vector3::ZERO, Vector3::splat(0.5), Quaternion::IDENTITY, Vector3::UNIT_Z, 10.0, filter)
            .expect("box_cast should hit target");
        assert_eq!(box_hit.entity, target);

        let capsule_hit = world
            .capsule_cast(Vector3::ZERO, 0.5, 0.25, Quaternion::IDENTITY, Vector3::UNIT_Z, 10.0, filter)
            .expect("capsule_cast should hit target");
        assert_eq!(capsule_hit.entity, target);

        assert!(world.check_sphere(Vector3::new(0.0, 0.0, 5.0), 0.5, filter));
        assert!(!world.check_sphere(Vector3::new(20.0, 0.0, 0.0), 0.5, filter));

        assert!(world.check_box(Vector3::new(0.0, 0.0, 5.0), Vector3::splat(0.5), Quaternion::IDENTITY, filter));
        assert!(!world.check_box(
            Vector3::new(20.0, 0.0, 0.0),
            Vector3::splat(0.5),
            Quaternion::IDENTITY,
            filter
        ));

        assert!(world.check_capsule(Vector3::new(0.0, 0.0, 5.0), 0.5, 0.25, Quaternion::IDENTITY, filter));
        assert!(!world.check_capsule(Vector3::new(20.0, 0.0, 0.0), 0.5, 0.25, Quaternion::IDENTITY, filter));

        assert!(world.check_point(Vector3::new(0.0, 0.0, 5.0), filter));
        assert!(!world.check_point(Vector3::new(20.0, 0.0, 0.0), filter));
    }
