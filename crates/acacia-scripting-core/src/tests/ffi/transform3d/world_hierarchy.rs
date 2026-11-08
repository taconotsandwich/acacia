    // ---- Ancestor-chain helpers (cross-entity same-frame visibility) ----

    fn set_transform_full(entity: FfiEntity, position: Vec3, rotation: Quat, scale: Vec3) {
        set_transform(
            entity,
            FfiTransform3D {
                position: FfiVec3::from(position),
                rotation: FfiQuat::from(rotation),
                scale: FfiVec3::from(scale),
            },
        );
    }

    fn set_parent(child: FfiEntity, parent: FfiEntity) {
        let status = crate::ffi::hierarchy::acacia_entity_set_parent(child, parent);
        assert_eq!(status, StatusCode::Ok);
    }

    fn remove_parent(child: FfiEntity) {
        let status = crate::ffi::hierarchy::acacia_entity_remove_parent(child);
        assert_eq!(status, StatusCode::Ok);
    }

    /// Add a `LocalTransform3D` + `GlobalTransform3D` to a fresh entity and parent
    /// it under `parent` (maintaining the `Children` list so propagation walks
    /// the subtree). Returns the live (post-propagation) global is the caller's
    /// job to establish.
    fn spawn_under(
        world: &mut World,
        parent: acacia_core::Entity,
        local: LocalTransform3D,
    ) -> acacia_core::Entity {
        let e = world.spawn();
        world.add_component(e, local);
        world.add_component(e, GlobalTransform3D::identity());
        world.set_parent(e, parent);
        e
    }

    /// Grandparent chain (depth 3): a same-frame write at the TOP is reflected at
    /// the BOTTOM, and simultaneous writes at multiple levels compose correctly.
    #[test]
    fn grandparent_chain_multi_level_writes_compose() {
        let mut world = fresh_world();
        // Grandparent at origin, parent local (+2 x), child local (+3 x).
        let gp = world.spawn();
        world.add_component(gp, LocalTransform3D::identity());
        world.add_component(gp, GlobalTransform3D::identity());
        let parent = spawn_under(
            &mut world,
            gp,
            LocalTransform3D {
                position: Vec3::new(2.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        let child = spawn_under(
            &mut world,
            parent,
            LocalTransform3D {
                position: Vec3::new(3.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.propagate_transforms_3d();
        // Sanity: start-of-phase child world = 0 + 2 + 3 = 5.
        assert_vec3_eq(
            world
                .get_component::<GlobalTransform3D>(child)
                .unwrap()
                .position,
            Vec3::new(5.0, 0.0, 0.0),
            "start-of-phase child world",
        );

        let gp_ffi = FfiEntity::from(gp);
        let parent_ffi = FfiEntity::from(parent);
        let child_ffi = FfiEntity::from(child);

        enter_world(&mut world, |_| {
            enter_deferred();
            begin_script_overlay();

            // (a) Write only at the TOP: move grandparent to (10,0,0). Child must read
            // 10 + 2 + 3 = 15.
            set_position(gp_ffi, 10.0, 0.0, 0.0);
            assert_vec3_eq(
                get_global_position(child_ffi),
                Vec3::new(15.0, 0.0, 0.0),
                "grandparent move alone must reach the grandchild",
            );

            // (b) Add writes at parent and child too: parent local -> (+5 x), child
            // local -> (+1 x). Child must read 10 + 5 + 1 = 16.
            set_position(parent_ffi, 5.0, 0.0, 0.0);
            set_position(child_ffi, 1.0, 0.0, 0.0);
            assert_vec3_eq(
                get_global_position(child_ffi),
                Vec3::new(16.0, 0.0, 0.0),
                "multi-level writes must compose down the chain",
            );

            end_script_overlay();
            exit_deferred();
            let _ = take_commands();
        })
        .expect("no world is bound");
    }

    /// FLUSH-EQUIVALENCE GOLDEN: a spread of local/world writes (translations,
    /// rotations, scales) across a small hierarchy. Same-frame overlaid world
    /// reads must EQUAL the post-flush propagated globals, bit-for-bit — the
    /// read-path uses the identical `combine` math in the identical order, so the
    /// agreement is exact, not epsilon. (Asserted with a tiny 1e-5 tolerance only
    /// to absorb the f32 noise of building the same affine twice; in practice the
    /// values are identical.)
    #[test]
    fn flush_equivalence_golden_matches_propagation() {
        let mut world = fresh_world();

        // Hierarchy: root -> a -> b, plus root -> c (sibling branch).
        let root = world.spawn();
        world.add_component(
            root,
            LocalTransform3D {
                position: Vec3::new(1.0, -2.0, 0.5),
                rotation: Quat::from_rotation_z(0.3),
                scale: Vec3::new(1.5, 1.5, 1.5),
            },
        );
        world.add_component(root, GlobalTransform3D::identity());
        let a = spawn_under(
            &mut world,
            root,
            LocalTransform3D {
                position: Vec3::new(2.0, 0.0, 1.0),
                rotation: Quat::from_rotation_y(0.7),
                scale: Vec3::new(2.0, 1.0, 1.0),
            },
        );
        let b = spawn_under(
            &mut world,
            a,
            LocalTransform3D {
                position: Vec3::new(0.0, 3.0, -1.0),
                rotation: Quat::from_rotation_x(0.4),
                scale: Vec3::new(1.0, 1.0, 2.0),
            },
        );
        let c = spawn_under(
            &mut world,
            root,
            LocalTransform3D {
                position: Vec3::new(-1.0, 1.0, 1.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.propagate_transforms_3d();
        // NB: we deliberately do NOT clear change bits here. The flush path
        // mutates locals in place via `get_component_mut`, which does not set
        // dirty bits, so propagation relies on the spawn-time added/dirty bits
        // (still live this frame) to recompute — exactly as the production frame
        // does (writes land before the in-frame change bits are cleared).

        let root_ffi = FfiEntity::from(root);
        let a_ffi = FfiEntity::from(a);
        let b_ffi = FfiEntity::from(b);
        let c_ffi = FfiEntity::from(c);

        let (reads, same_frame) = enter_world(&mut world, |_| {
            enter_deferred();
            begin_script_overlay();

            // A pseudo-random-ish spread of writes across levels and kinds.
            // root: full transform write (translate + rotate + scale).
            set_transform_full(
                root_ffi,
                Vec3::new(5.0, 6.0, -3.0),
                Quat::from_rotation_y(1.1),
                Vec3::new(2.0, 2.0, 2.0),
            );
            // a: position only (local).
            set_position(a_ffi, -4.0, 2.0, 3.0);
            // b: full transform (rotation + scale + translation).
            set_transform_full(
                b_ffi,
                Vec3::new(1.0, -1.0, 0.5),
                Quat::from_rotation_z(0.9) * Quat::from_rotation_x(0.2),
                Vec3::new(0.5, 1.5, 1.0),
            );
            // c untouched (sibling): its world still changes because root moved.

            // Capture same-frame overlaid reads for every node.
            let same_frame: Vec<(acacia_core::Entity, FfiEntity)> =
                vec![(root, root_ffi), (a, a_ffi), (b, b_ffi), (c, c_ffi)];
            let reads: Vec<(Vec3, Quat, Vec3)> = same_frame
                .iter()
                .map(|&(_, ffi)| get_global_transform(ffi))
                .collect();

            // Tear down the deferred scope and apply the writes, then propagate.
            end_script_overlay();
            exit_deferred();
            (reads, same_frame)
        })
        .expect("no world is bound");
        crate::script_commands::flush_core_commands(&mut world);
        world.propagate_transforms_3d();

        for (i, &(entity, _)) in same_frame.iter().enumerate() {
            let g = *world.get_component::<GlobalTransform3D>(entity).unwrap();
            let (rp, rr, rs) = reads[i];
            assert_vec3_eq(rp, g.position, "flush-equivalence position");
            assert_quat_eq(rr, g.rotation, "flush-equivalence rotation");
            assert_vec3_eq(rs, g.scale, "flush-equivalence scale");
        }
    }

    /// Pending reparent: reparent A under B via the overlay, move B, then read A's
    /// world pose the SAME frame -> A composes under the NEW parent. Also covers
    /// reparent-to-root.
    #[test]
    fn pending_reparent_reads_under_new_parent() {
        let mut world = fresh_world();
        // a starts as a root at (1,0,0); b is a root at (50,0,0).
        let a = world.spawn();
        world.add_component(
            a,
            LocalTransform3D {
                position: Vec3::new(1.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.add_component(a, GlobalTransform3D::identity());
        let b = world.spawn();
        world.add_component(b, LocalTransform3D::identity());
        world.add_component(b, GlobalTransform3D::identity());
        world.propagate_transforms_3d();

        let a_ffi = FfiEntity::from(a);
        let b_ffi = FfiEntity::from(b);

        enter_world(&mut world, |_| {
            enter_deferred();
            begin_script_overlay();

            // Reparent A under B (overlay), then move B to (50,0,0). A keeps its local
            // (1,0,0); under B at (50,0,0) its world is (51,0,0).
            set_parent(a_ffi, b_ffi);
            set_position(b_ffi, 50.0, 0.0, 0.0);
            assert_vec3_eq(
                get_global_position(a_ffi),
                Vec3::new(51.0, 0.0, 0.0),
                "A must compose under its NEW (pending) parent B's same-frame move",
            );

            end_script_overlay();
            exit_deferred();
            let _ = take_commands();
        })
        .expect("no world is bound");
    }

    /// Reparent-to-root: a child detached from its parent this frame reads its own
    /// local as world (no stale parent contribution).
    #[test]
    fn pending_reparent_to_root_drops_parent_contribution() {
        let mut world = fresh_world();
        let parent = world.spawn();
        world.add_component(
            parent,
            LocalTransform3D {
                position: Vec3::new(100.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.add_component(parent, GlobalTransform3D::identity());
        let child = spawn_under(
            &mut world,
            parent,
            LocalTransform3D {
                position: Vec3::new(5.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.propagate_transforms_3d();
        // Sanity: child world = 105 under the parent.
        assert_vec3_eq(
            world
                .get_component::<GlobalTransform3D>(child)
                .unwrap()
                .position,
            Vec3::new(105.0, 0.0, 0.0),
            "start-of-phase child world under parent",
        );

        let child_ffi = FfiEntity::from(child);

        enter_world(&mut world, |_| {
            enter_deferred();
            begin_script_overlay();

            // Detach the child to root this frame: its local (5,0,0) becomes world.
            remove_parent(child_ffi);
            assert_vec3_eq(
                get_global_position(child_ffi),
                Vec3::new(5.0, 0.0, 0.0),
                "detached child must read its local as world (parent dropped same-frame)",
            );

            end_script_overlay();
            exit_deferred();
            let _ = take_commands();
        })
        .expect("no world is bound");
    }

    /// Rotation + scale composition: a parent rotated +90deg about Y with a child
    /// offset +1 on local X. The child's world position must rotate accordingly
    /// (to ~(0,0,-1)), and a parent scale must multiply the child's world offset.
    #[test]
    fn rotation_and_scale_compose_through_ancestor() {
        let mut world = fresh_world();
        let parent = world.spawn();
        world.add_component(parent, LocalTransform3D::identity());
        world.add_component(parent, GlobalTransform3D::identity());
        let child = spawn_under(
            &mut world,
            parent,
            LocalTransform3D {
                position: Vec3::new(1.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.propagate_transforms_3d();

        let parent_ffi = FfiEntity::from(parent);
        let child_ffi = FfiEntity::from(child);

        enter_world(&mut world, |_| {
            enter_deferred();
            begin_script_overlay();

            // Rotate the parent +90deg about Y this frame. Child local +X -> world -Z.
            set_transform_full(
                parent_ffi,
                Vec3::ZERO,
                Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
                Vec3::ONE,
            );
            assert_vec3_eq(
                get_global_position(child_ffi),
                Vec3::new(0.0, 0.0, -1.0),
                "child world must rotate with the same-frame parent rotation",
            );
            // Child world rotation equals the parent rotation (child local identity).
            assert_quat_eq(
                get_global_rotation(child_ffi),
                Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
                "child world rotation must inherit the parent's same-frame rotation",
            );

            // Now also scale the parent by 3 uniform: child world offset scales to 3.
            set_transform_full(
                parent_ffi,
                Vec3::ZERO,
                Quat::IDENTITY,
                Vec3::new(3.0, 3.0, 3.0),
            );
            assert_vec3_eq(
                get_global_position(child_ffi),
                Vec3::new(3.0, 0.0, 0.0),
                "parent scale must multiply the child's world offset",
            );

            end_script_overlay();
            exit_deferred();
            let _ = take_commands();
        })
        .expect("no world is bound");
    }

    /// Fast-path guard: an entity the script did not touch reads its live global
    /// even when an UNRELATED entity (not an ancestor) has pending writes. The
    /// walk must not false-dirty a clean chain.
    #[test]
    fn unrelated_entity_writes_do_not_dirty_clean_chain() {
        let mut world = fresh_world();
        let clean = spawn_root(
            &mut world,
            LocalTransform3D {
                position: Vec3::new(7.0, 8.0, 9.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        let unrelated = spawn_root(&mut world, LocalTransform3D::identity());
        world.propagate_transforms_3d();

        enter_world(&mut world, |_| {
            enter_deferred();
            begin_script_overlay();

            // Write to the UNRELATED root only.
            set_position(unrelated, 1000.0, 0.0, 0.0);

            // The clean, unrelated entity must still read its live global.
            assert_vec3_eq(
                get_global_position(clean),
                Vec3::new(7.0, 8.0, 9.0),
                "clean entity must read live global despite an unrelated pending write",
            );

            end_script_overlay();
            exit_deferred();
            let _ = take_commands();
        })
        .expect("no world is bound");
    }

    /// Cycle / dangling-parent robustness: a transient overlay-induced parent
    /// cycle (A -> B -> A) must not hang; the read falls back to the live global.
    #[test]
    fn overlay_parent_cycle_falls_back_to_live() {
        let mut world = fresh_world();
        let a = spawn_root(
            &mut world,
            LocalTransform3D {
                position: Vec3::new(1.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        let b = spawn_root(
            &mut world,
            LocalTransform3D {
                position: Vec3::new(2.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.propagate_transforms_3d();
        let a_entity = acacia_core::Entity::from(a);
        let b_entity = acacia_core::Entity::from(b);

        enter_world(&mut world, |_| {
            enter_deferred();
            begin_script_overlay();

            // Forge a cycle directly in the parent overlay: A's parent is B, B's is A.
            crate::script_commands::overlay_record_parent(a_entity, Some(b_entity));
            crate::script_commands::overlay_record_parent(b_entity, Some(a_entity));

            // Must terminate (visited guard) and fall back to the live global.
            assert_vec3_eq(
                get_global_position(a),
                Vec3::new(1.0, 0.0, 0.0),
                "cycle must fall back to A's live global, not hang",
            );
            assert_vec3_eq(
                get_global_position(b),
                Vec3::new(2.0, 0.0, 0.0),
                "cycle must fall back to B's live global, not hang",
            );

            end_script_overlay();
            exit_deferred();
            let _ = take_commands();
        })
        .expect("no world is bound");
    }

    /// A parent with no 3D transform (a general node) leaves its 3D child a
    /// transform root, so a same-frame move of a 3D node above that parent does
    /// not reach the child's world read.
    #[test]
    fn world_read_stops_at_a_transformless_parent() {
        let mut world = fresh_world();
        let top = acacia_core::Entity::from(spawn_root(
            &mut world,
            LocalTransform3D {
                position: Vec3::new(10.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        ));
        let general = world.spawn();
        world.set_parent(general, top);
        let child = spawn_under(
            &mut world,
            general,
            LocalTransform3D {
                position: Vec3::new(3.0, 4.0, 5.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.propagate_transforms_3d();
        let top_ffi = FfiEntity::from(top);
        let child_ffi = FfiEntity::from(child);

        enter_world(&mut world, |_| {
            enter_deferred();
            begin_script_overlay();

            set_position(top_ffi, 50.0, 0.0, 0.0);
            assert_vec3_eq(
                get_global_position(child_ffi),
                Vec3::new(3.0, 4.0, 5.0),
                "the child of a transformless parent reads its own local as world",
            );

            end_script_overlay();
            exit_deferred();
            let _ = take_commands();
        })
        .expect("no world is bound");
    }
