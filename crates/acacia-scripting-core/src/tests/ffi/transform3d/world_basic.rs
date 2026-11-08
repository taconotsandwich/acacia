    /// FAILING-FIRST repro for engine finding #48: a root entity's own
    /// same-frame world-position write must be visible to a same-frame
    /// world-position read.
    #[test]
    fn root_world_position_read_your_writes() {
        let mut world = fresh_world();
        let e = spawn_root(&mut world, LocalTransform3D::identity());
        enter_world(&mut world, |_| {
            enter_deferred();
            begin_script_overlay();

            // C#'s WorldPosition setter on a root translates to a local-position write.
            set_position(e, 5.0, 6.0, 7.0);
            let got = get_global_position(e);

            assert_vec3_eq(
                got,
                Vec3::new(5.0, 6.0, 7.0),
                "same-frame world-position read must observe own write",
            );

            end_script_overlay();
            exit_deferred();
            let _ = take_commands();
        })
        .expect("no world is bound");
    }

    /// World-rotation same-frame read-back, plus the derived Forward (+Z) read
    /// that C#'s `Forward` property computes from `WorldRotation`.
    #[test]
    fn root_world_rotation_and_forward_read_your_writes() {
        let mut world = fresh_world();
        let e = spawn_root(&mut world, LocalTransform3D::identity());
        enter_world(&mut world, |_| {
            enter_deferred();
            begin_script_overlay();

            // C#'s WorldRotation setter on a root translates to a full local-transform
            // write (LocalRotation reads the local transform then re-sets it).
            let rot = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
            set_transform(
                e,
                FfiTransform3D {
                    position: FfiVec3 {
                        x: 0.0,
                        y: 0.0,
                        z: 0.0,
                    },
                    rotation: FfiQuat::from(rot),
                    scale: FfiVec3 {
                        x: 1.0,
                        y: 1.0,
                        z: 1.0,
                    },
                },
            );

            assert_quat_eq(
                get_global_rotation(e),
                rot,
                "same-frame world-rotation read must observe own write",
            );

            // Forward = rotate local +Z by WorldRotation. Rotating +Z by +90deg about
            // Y yields +X.
            let forward = Quat::from(FfiQuat::from(get_global_rotation(e))) * Vec3::Z;
            assert_vec3_eq(
                forward,
                Vec3::X,
                "derived Forward must reflect the just-written world rotation",
            );

            end_script_overlay();
            exit_deferred();
            let _ = take_commands();
        })
        .expect("no world is bound");
    }

    /// Mixed sequence: a LOCAL position write on a root must also be visible to a
    /// same-frame WORLD position read (root local == world), and the full global
    /// transform must merge the overlaid field over the live rotation/scale.
    #[test]
    fn local_write_then_world_read_is_coherent_on_root() {
        let mut world = fresh_world();
        let e = spawn_root(
            &mut world,
            LocalTransform3D {
                position: Vec3::ZERO,
                rotation: Quat::from_rotation_z(0.5),
                scale: Vec3::new(2.0, 2.0, 2.0),
            },
        );
        enter_world(&mut world, |_| {
            enter_deferred();
            begin_script_overlay();

            set_position(e, 1.0, 2.0, 3.0);
            let (pos, rot, scale) = get_global_transform(e);

            assert_vec3_eq(
                pos,
                Vec3::new(1.0, 2.0, 3.0),
                "overlaid local position must read through to the world transform",
            );
            assert_quat_eq(
                rot,
                Quat::from_rotation_z(0.5),
                "untouched world rotation must come from the live transform",
            );
            assert_vec3_eq(
                scale,
                Vec3::new(2.0, 2.0, 2.0),
                "untouched world scale must come from the live transform",
            );

            end_script_overlay();
            exit_deferred();
            let _ = take_commands();
        })
        .expect("no world is bound");
    }

    /// After the frame boundary the deferred write lands in the live world, and a
    /// next-frame world read (post-propagation) agrees with the same-frame
    /// overlaid read. No divergence across the boundary.
    #[test]
    fn world_read_back_agrees_across_frame_boundary() {
        let mut world = fresh_world();
        let e = spawn_root(&mut world, LocalTransform3D::identity());
        let entity = acacia_core::Entity::from(e);
        let same_frame = enter_world(&mut world, |_| {
            enter_deferred();

            begin_script_overlay();
            set_position(e, 9.0, 8.0, 7.0);
            let same_frame = get_global_position(e);
            end_script_overlay();

            same_frame
        })
        .expect("no world is bound");
        exit_deferred();
        crate::script_commands::flush_core_commands(&mut world);
        // Propagation recomputes GlobalTransform3D from the now-live local write.
        world.propagate_transforms_3d();

        let next_frame = world
            .get_component::<GlobalTransform3D>(entity)
            .unwrap()
            .position;
        assert_vec3_eq(
            next_frame,
            same_frame,
            "next-frame world position must match the same-frame overlaid read",
        );
        assert_vec3_eq(next_frame, Vec3::new(9.0, 8.0, 7.0), "write must be live");
    }

    /// A PARENTED entity's own world-position write reads back correctly: the
    /// overlay must NOT double-apply the parent transform. C#'s WorldPosition
    /// setter computes the local from the parent's world, writes local; the world
    /// getter recombines parent-global with overlaid-local to reproduce the value.
    #[test]
    fn parented_world_position_own_read_your_writes() {
        let mut world = fresh_world();
        // Parent translated to (10,0,0), rotated +90deg about Y, uniform scale 2.
        let parent_rot = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        let parent = world.spawn();
        let parent_local = LocalTransform3D {
            position: Vec3::new(10.0, 0.0, 0.0),
            rotation: parent_rot,
            scale: Vec3::new(2.0, 2.0, 2.0),
        };
        world.add_component(parent, parent_local);
        world.add_component(
            parent,
            GlobalTransform3D {
                position: parent_local.position,
                rotation: parent_local.rotation,
                scale: parent_local.scale,
            },
        );

        // Child under that parent, starting at local origin.
        let child = world.spawn();
        world.add_component(child, LocalTransform3D::identity());
        world.add_component(child, GlobalTransform3D::identity());
        world.add_component(child, Parent(parent));
        // Establish the child's start-of-phase global via real propagation.
        world.propagate_transforms_3d();

        let child_ffi = FfiEntity::from(child);
        let parent_global = *world.get_component::<GlobalTransform3D>(parent).unwrap();

        enter_world(&mut world, |_| {
            enter_deferred();
            begin_script_overlay();

            // Emulate C#'s WorldPosition setter for a parented node: compute local
            // from desired world and the parent's world, then write local.
            let desired_world = Vec3::new(3.0, 4.0, 5.0);
            let unrotated = parent_global.rotation.inverse() * (desired_world - parent_global.position);
            let local = unrotated / parent_global.scale;
            set_position(child_ffi, local.x, local.y, local.z);

            let got = get_global_position(child_ffi);
            assert_vec3_eq(
                got,
                desired_world,
                "parented own world-write must read back as the written world value (no double parent math)",
            );

            end_script_overlay();
            exit_deferred();
            let _ = take_commands();
        })
        .expect("no world is bound");
    }

    /// FLIPPED (was `world_read_of_child_is_stale_when_parent_moved_known_limitation`):
    /// moving a PARENT and reading a CHILD's world position the SAME frame now
    /// reflects the parent's move. The read-through walks the ancestor chain,
    /// finds the dirty parent, and recombines the child's (untouched) local over
    /// the parent's overlaid global.
    #[test]
    fn world_read_of_child_reflects_same_frame_parent_move() {
        let mut world = fresh_world();
        let parent = world.spawn();
        world.add_component(parent, LocalTransform3D::identity());
        world.add_component(parent, GlobalTransform3D::identity());

        let child = world.spawn();
        world.add_component(child, LocalTransform3D::identity());
        world.add_component(child, GlobalTransform3D::identity());
        world.set_parent(child, parent);
        world.propagate_transforms_3d();

        let parent_ffi = FfiEntity::from(parent);
        let child_ffi = FfiEntity::from(child);

        enter_world(&mut world, |_| {
            enter_deferred();
            begin_script_overlay();

            // Move the PARENT this frame.
            set_position(parent_ffi, 100.0, 0.0, 0.0);

            // The CHILD (untouched by this script) now reads the world position it
            // WILL have after propagation: child local identity under parent at
            // (100,0,0) -> (100,0,0).
            let child_world = get_global_position(child_ffi);
            assert_vec3_eq(
                child_world,
                Vec3::new(100.0, 0.0, 0.0),
                "child world must reflect the same-frame parent move through the ancestor chain",
            );

            end_script_overlay();
            exit_deferred();
            let _ = take_commands();
        })
        .expect("no world is bound");
    }

    /// An entity the script did not touch (no overlay entry) reads the live
    /// GlobalTransform3D unchanged: the read-through must not perturb the
    /// non-overlaid path.
    #[test]
    fn untouched_entity_reads_live_global_unchanged() {
        let mut world = fresh_world();
        let e = spawn_root(
            &mut world,
            LocalTransform3D {
                position: Vec3::new(1.0, 2.0, 3.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        enter_world(&mut world, |_| {
            enter_deferred();
            begin_script_overlay();

            // No write for `e`.
            let got = get_global_position(e);
            assert_vec3_eq(
                got,
                Vec3::new(1.0, 2.0, 3.0),
                "untouched entity must read its live global position",
            );

            end_script_overlay();
            exit_deferred();
            let _ = take_commands();
        })
        .expect("no world is bound");
    }

