mod world_space_read_your_writes_tests_2d {
    //! Read-your-writes for the WORLD-space 2D transform getters, the 2D analog
    //! of `world_space_read_your_writes_tests` in `ffi/transform3d.rs`. The local
    //! getters already merge the per-field 2D overlay (see the `tests` module
    //! above); these tests guard that a script's write to a world-space property
    //! is visible to a same-frame read of that property on the entity itself AND
    //! through the full ancestor chain: a same-frame write to any ANCESTOR
    //! (transform field or pending reparent) is reflected in a child's 2D world
    //! read, recomputed via the same `combine_2d` composition propagation uses.
    //! The 2D getters never even got the per-entity (35b7c177) fix, so both
    //! layers are covered here. The centerpiece is
    //! `flush_equivalence_golden_matches_propagation_2d`, which asserts same-frame
    //! overlaid reads equal the post-flush propagated globals.

    use super::*;
    use crate::ffi::world_ptr::enter_world;
    use crate::script_commands::{
        begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, take_commands,
    };
    use acacia_ecs::hierarchy::{Children, Parent};
    use acacia_ecs::world::World;
    use glam::Vec2;
    use std::f32::consts::FRAC_PI_2;

    const EPS: f32 = 1e-5;

    fn fresh_world() -> World {
        exit_deferred();
        let _ = take_commands();
        end_script_overlay();

        let mut world = World::new();
        world.register_component::<LocalTransform2D>("LocalTransform2D");
        world.register_component::<GlobalTransform2D>("GlobalTransform2D");
        world.register_component::<Parent>("Parent");
        world.register_component::<Children>("Children");
        world
    }

    fn assert_vec2_eq(actual: Vec2, expected: Vec2, ctx: &str) {
        assert!(
            (actual.x - expected.x).abs() < EPS && (actual.y - expected.y).abs() < EPS,
            "{ctx}: expected {expected:?}, got {actual:?}",
        );
    }

    fn assert_f32_eq(actual: f32, expected: f32, ctx: &str) {
        assert!(
            (actual - expected).abs() < EPS,
            "{ctx}: expected {expected}, got {actual}",
        );
    }

    fn set_position(entity: FfiEntity, x: f32, y: f32) {
        let pos = FfiVec2 { x, y };
        let status = acacia_entity_set_position_2d(entity, Some(&pos));
        assert_eq!(status, StatusCode::Ok);
    }

    fn set_transform_full(entity: FfiEntity, position: Vec2, rotation: f32, scale: Vec2) {
        let t = FfiTransform2D {
            position: FfiVec2 {
                x: position.x,
                y: position.y,
            },
            rotation,
            scale: FfiVec2 {
                x: scale.x,
                y: scale.y,
            },
        };
        let status = acacia_entity_set_transform_2d(entity, Some(&t));
        assert_eq!(status, StatusCode::Ok);
    }

    fn set_parent(child: FfiEntity, parent: FfiEntity) {
        let status = crate::ffi::hierarchy::acacia_entity_set_parent(child, parent);
        assert_eq!(status, StatusCode::Ok);
    }

    fn remove_parent(child: FfiEntity) {
        let status = crate::ffi::hierarchy::acacia_entity_remove_parent(child);
        assert_eq!(status, StatusCode::Ok);
    }

    fn get_global_position(entity: FfiEntity) -> Vec2 {
        let mut out = std::mem::MaybeUninit::uninit();
        let status = acacia_entity_get_global_position_2d(entity, Some(&mut out));
        assert_eq!(status, StatusCode::Ok);
        // SAFETY: the export returned Ok, so it wrote the slot.
        let out: FfiVec2 = unsafe { out.assume_init() };
        Vec2::new(out.x, out.y)
    }

    fn get_global_rotation(entity: FfiEntity) -> f32 {
        let mut out = std::mem::MaybeUninit::uninit();
        let status = acacia_entity_get_global_rotation_2d(entity, Some(&mut out));
        assert_eq!(status, StatusCode::Ok);
        // SAFETY: the export returned Ok, so it wrote the slot.
        unsafe { out.assume_init() }
    }

    fn get_global_transform(entity: FfiEntity) -> (Vec2, f32, Vec2) {
        let mut out = std::mem::MaybeUninit::uninit();
        let status = acacia_entity_get_global_transform_2d(entity, Some(&mut out));
        assert_eq!(status, StatusCode::Ok);
        // SAFETY: the export returned Ok, so it wrote the slot.
        let out: FfiTransform2D = unsafe { out.assume_init() };
        (
            Vec2::new(out.position.x, out.position.y),
            out.rotation,
            Vec2::new(out.scale.x, out.scale.y),
        )
    }

    fn spawn_root(world: &mut World, local: LocalTransform2D) -> FfiEntity {
        let e = world.spawn();
        world.add_component(e, local);
        world.add_component(e, GlobalTransform2D::identity());
        FfiEntity::from(e)
    }

    /// Add `LocalTransform2D` + `GlobalTransform2D` to a fresh entity and parent
    /// it under `parent` (maintaining the `Children` list so propagation walks
    /// the subtree).
    fn spawn_under(
        world: &mut World,
        parent: acacia_core::Entity,
        local: LocalTransform2D,
    ) -> acacia_core::Entity {
        let e = world.spawn();
        world.add_component(e, local);
        world.add_component(e, GlobalTransform2D::identity());
        world.set_parent(e, parent);
        e
    }

    fn local_at(x: f32, y: f32) -> LocalTransform2D {
        LocalTransform2D {
            position: Vec2::new(x, y),
            rotation: 0.0,
            scale: Vec2::ONE,
        }
    }

    // ---- Layer 1: per-entity own same-frame world reads ----

    /// Own same-frame local write is reflected in the entity's world read (a root,
    /// so world == local). Covers position + rotation + scale via a full write.
    #[test]
    fn own_world_read_reflects_same_frame_write_2d() {
        let mut world = fresh_world();
        let e = spawn_root(&mut world, local_at(1.0, 2.0));
        world.propagate_transforms_2d();

        enter_world(&mut world, |_| {
            enter_deferred();
            begin_script_overlay();

            // Position only first.
            set_position(e, 5.0, 6.0);
            assert_vec2_eq(
                get_global_position(e),
                Vec2::new(5.0, 6.0),
                "root world position reflects own same-frame position write",
            );

            // Full transform: position + rotation + scale.
            set_transform_full(e, Vec2::new(7.0, 8.0), FRAC_PI_2, Vec2::new(2.0, 3.0));
            let (p, r, s) = get_global_transform(e);
            assert_vec2_eq(
                p,
                Vec2::new(7.0, 8.0),
                "own world position after full write",
            );
            assert_f32_eq(r, FRAC_PI_2, "own world rotation after full write");
            assert_vec2_eq(s, Vec2::new(2.0, 3.0), "own world scale after full write");
            assert_f32_eq(
                get_global_rotation(e),
                FRAC_PI_2,
                "dedicated world-rotation getter agrees",
            );

            end_script_overlay();
            exit_deferred();
            let _ = take_commands();
        })
        .expect("no world is bound");
    }

    #[test]
    fn phase_transform_overlay_survives_callback_boundaries_without_requeue() {
        let mut world = fresh_world();
        let entity = spawn_root(&mut world, local_at(0.0, 0.0));
        world.propagate_transforms_2d();
        enter_world(&mut world, |_| {
            enter_deferred();
            begin_script_overlay();

            set_position(entity, 5.0, 6.0);
            begin_script_overlay();
            assert_vec2_eq(
                get_global_position(entity),
                Vec2::new(5.0, 6.0),
                "second callback world read",
            );
            begin_script_overlay();
            assert_vec2_eq(
                get_global_position(entity),
                Vec2::new(5.0, 6.0),
                "third callback world read",
            );
            assert_eq!(take_commands().len(), 1);

            end_script_overlay();
            exit_deferred();
        })
        .expect("no world is bound");
    }

    // ---- Layer 2: cross-entity (ancestor) same-frame visibility ----

    /// THE HEADLINE: move a PARENT and read a CHILD's 2D world position the same
    /// frame -> the child reflects the parent's move through the ancestor walk.
    #[test]
    fn world_read_of_child_reflects_same_frame_parent_move_2d() {
        let mut world = fresh_world();
        let parent = world.spawn();
        world.add_component(parent, LocalTransform2D::identity());
        world.add_component(parent, GlobalTransform2D::identity());
        let child = spawn_under(&mut world, parent, LocalTransform2D::identity());
        world.propagate_transforms_2d();

        let parent_ffi = FfiEntity::from(parent);
        let child_ffi = FfiEntity::from(child);

        enter_world(&mut world, |_| {
            enter_deferred();
            begin_script_overlay();

            // Move the PARENT this frame to (100, 0).
            set_position(parent_ffi, 100.0, 0.0);

            // The CHILD (untouched) now reads the world position it WILL have after
            // propagation: child local identity under parent at (100,0) -> (100,0).
            assert_vec2_eq(
                get_global_position(child_ffi),
                Vec2::new(100.0, 0.0),
                "child 2D world must reflect the same-frame parent move",
            );

            end_script_overlay();
            exit_deferred();
            let _ = take_commands();
        })
        .expect("no world is bound");
    }

    /// Grandparent chain (depth 3): a same-frame write at the TOP reaches the
    /// BOTTOM, and simultaneous writes at multiple levels compose correctly.
    #[test]
    fn grandparent_chain_multi_level_writes_compose_2d() {
        let mut world = fresh_world();
        let gp = world.spawn();
        world.add_component(gp, LocalTransform2D::identity());
        world.add_component(gp, GlobalTransform2D::identity());
        let parent = spawn_under(&mut world, gp, local_at(2.0, 0.0));
        let child = spawn_under(&mut world, parent, local_at(3.0, 0.0));
        world.propagate_transforms_2d();
        // Sanity: start-of-phase child world = 0 + 2 + 3 = 5.
        assert_vec2_eq(
            world
                .get_component::<GlobalTransform2D>(child)
                .unwrap()
                .position,
            Vec2::new(5.0, 0.0),
            "start-of-phase child world",
        );

        let gp_ffi = FfiEntity::from(gp);
        let parent_ffi = FfiEntity::from(parent);
        let child_ffi = FfiEntity::from(child);

        enter_world(&mut world, |_| {
            enter_deferred();
            begin_script_overlay();

            // (a) Write only at the TOP: move grandparent to (10,0). Child reads
            // 10 + 2 + 3 = 15.
            set_position(gp_ffi, 10.0, 0.0);
            assert_vec2_eq(
                get_global_position(child_ffi),
                Vec2::new(15.0, 0.0),
                "grandparent move alone must reach the grandchild",
            );

            // (b) Add writes at parent and child: parent local -> (+5,0), child local
            // -> (+1,0). Child reads 10 + 5 + 1 = 16.
            set_position(parent_ffi, 5.0, 0.0);
            set_position(child_ffi, 1.0, 0.0);
            assert_vec2_eq(
                get_global_position(child_ffi),
                Vec2::new(16.0, 0.0),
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
    /// reads must EQUAL the post-flush propagated globals. The read-path uses the
    /// identical `combine_2d` math in the identical order, so agreement is exact
    /// bar the f32 noise of decomposing the same affine twice (EPS = 1e-5).
    #[test]
    fn flush_equivalence_golden_matches_propagation_2d() {
        let mut world = fresh_world();

        // Hierarchy: root -> a -> b, plus root -> c (sibling branch).
        let root = world.spawn();
        world.add_component(
            root,
            LocalTransform2D {
                position: Vec2::new(1.0, -2.0),
                rotation: 0.3,
                scale: Vec2::new(1.5, 1.5),
            },
        );
        world.add_component(root, GlobalTransform2D::identity());
        let a = spawn_under(
            &mut world,
            root,
            LocalTransform2D {
                position: Vec2::new(2.0, 0.0),
                rotation: 0.7,
                scale: Vec2::new(2.0, 1.0),
            },
        );
        let b = spawn_under(
            &mut world,
            a,
            LocalTransform2D {
                position: Vec2::new(0.0, 3.0),
                rotation: 0.4,
                scale: Vec2::new(1.0, 2.0),
            },
        );
        let c = spawn_under(
            &mut world,
            root,
            LocalTransform2D {
                position: Vec2::new(-1.0, 1.0),
                rotation: 0.0,
                scale: Vec2::ONE,
            },
        );
        world.propagate_transforms_2d();
        // NB: we deliberately do NOT clear change bits here. The flush path
        // mutates locals via add_component/get_component_mut, which do not set
        // dirty bits on an existing component, so propagation relies on the
        // spawn-time added bits (still live this frame) to recompute — exactly as
        // the production frame does (writes land before in-frame bits clear).

        let root_ffi = FfiEntity::from(root);
        let a_ffi = FfiEntity::from(a);
        let b_ffi = FfiEntity::from(b);
        let c_ffi = FfiEntity::from(c);

        let (nodes, reads) = enter_world(&mut world, |_| {
            enter_deferred();
            begin_script_overlay();

            // A spread of writes across levels and kinds.
            // root: full transform write (translate + rotate + scale).
            set_transform_full(root_ffi, Vec2::new(5.0, 6.0), 1.1, Vec2::new(2.0, 2.0));
            // a: position only (local).
            set_position(a_ffi, -4.0, 2.0);
            // b: full transform (translation + rotation + scale).
            set_transform_full(b_ffi, Vec2::new(1.0, -1.0), 0.9, Vec2::new(0.5, 1.5));
            // c untouched (sibling): its world still changes because root moved.

            // Capture same-frame overlaid reads for every node.
            let nodes: Vec<(acacia_core::Entity, FfiEntity)> =
                vec![(root, root_ffi), (a, a_ffi), (b, b_ffi), (c, c_ffi)];
            let reads: Vec<(Vec2, f32, Vec2)> = nodes
                .iter()
                .map(|&(_, ffi)| get_global_transform(ffi))
                .collect();

            // Tear down the deferred scope, apply the writes, then propagate.
            end_script_overlay();
            exit_deferred();
            (nodes, reads)
        })
        .expect("no world is bound");
        crate::script_commands::flush_core_commands(&mut world);
        world.propagate_transforms_2d();

        for (i, &(entity, _)) in nodes.iter().enumerate() {
            let g = *world.get_component::<GlobalTransform2D>(entity).unwrap();
            let (rp, rr, rs) = reads[i];
            assert_vec2_eq(rp, g.position, "flush-equivalence position");
            assert_f32_eq(rr, g.rotation, "flush-equivalence rotation");
            assert_vec2_eq(rs, g.scale, "flush-equivalence scale");
        }
    }

    /// Pending reparent: reparent A under B via the overlay, move B, then read A's
    /// 2D world pose the SAME frame -> A composes under the NEW parent.
    #[test]
    fn pending_reparent_reads_under_new_parent_2d() {
        let mut world = fresh_world();
        // a starts as a root at (1,0); b is a root at origin.
        let a = world.spawn();
        world.add_component(a, local_at(1.0, 0.0));
        world.add_component(a, GlobalTransform2D::identity());
        let b = world.spawn();
        world.add_component(b, LocalTransform2D::identity());
        world.add_component(b, GlobalTransform2D::identity());
        world.propagate_transforms_2d();

        let a_ffi = FfiEntity::from(a);
        let b_ffi = FfiEntity::from(b);

        enter_world(&mut world, |_| {
            enter_deferred();
            begin_script_overlay();

            // Reparent A under B (overlay), then move B to (50,0). A keeps its local
            // (1,0); under B at (50,0) its world is (51,0).
            set_parent(a_ffi, b_ffi);
            set_position(b_ffi, 50.0, 0.0);
            assert_vec2_eq(
                get_global_position(a_ffi),
                Vec2::new(51.0, 0.0),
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
    fn pending_reparent_to_root_drops_parent_contribution_2d() {
        let mut world = fresh_world();
        let parent = world.spawn();
        world.add_component(parent, local_at(100.0, 0.0));
        world.add_component(parent, GlobalTransform2D::identity());
        let child = spawn_under(&mut world, parent, local_at(5.0, 0.0));
        world.propagate_transforms_2d();
        // Sanity: child world = 105 under the parent.
        assert_vec2_eq(
            world
                .get_component::<GlobalTransform2D>(child)
                .unwrap()
                .position,
            Vec2::new(105.0, 0.0),
            "start-of-phase child world under parent",
        );

        let child_ffi = FfiEntity::from(child);

        enter_world(&mut world, |_| {
            enter_deferred();
            begin_script_overlay();

            // Detach the child to root this frame: its local (5,0) becomes world.
            remove_parent(child_ffi);
            assert_vec2_eq(
                get_global_position(child_ffi),
                Vec2::new(5.0, 0.0),
                "detached child must read its local as world (parent dropped same-frame)",
            );

            end_script_overlay();
            exit_deferred();
            let _ = take_commands();
        })
        .expect("no world is bound");
    }

    /// Rotation + scale composition through an ancestor, per `combine_2d`'s
    /// semantics: a parent rotated +90deg with a child offset +1 on local X makes
    /// the child's world position rotate to (0,1) (+Y up), and a parent scale
    /// multiplies the child's world offset.
    #[test]
    fn rotation_and_scale_compose_through_ancestor_2d() {
        let mut world = fresh_world();
        let parent = world.spawn();
        world.add_component(parent, LocalTransform2D::identity());
        world.add_component(parent, GlobalTransform2D::identity());
        let child = spawn_under(&mut world, parent, local_at(1.0, 0.0));
        world.propagate_transforms_2d();

        let parent_ffi = FfiEntity::from(parent);
        let child_ffi = FfiEntity::from(child);

        enter_world(&mut world, |_| {
            enter_deferred();
            begin_script_overlay();

            // Rotate the parent +90deg this frame. Child local +X -> world +Y.
            set_transform_full(parent_ffi, Vec2::ZERO, FRAC_PI_2, Vec2::ONE);
            assert_vec2_eq(
                get_global_position(child_ffi),
                Vec2::new(0.0, 1.0),
                "child world must rotate with the same-frame parent rotation (+Y up)",
            );
            // Child world rotation equals the parent rotation (child local identity).
            assert_f32_eq(
                get_global_rotation(child_ffi),
                FRAC_PI_2,
                "child world rotation must inherit the parent's same-frame rotation",
            );

            // Now scale the parent by 3 uniform: child world offset scales to 3.
            set_transform_full(parent_ffi, Vec2::ZERO, 0.0, Vec2::new(3.0, 3.0));
            assert_vec2_eq(
                get_global_position(child_ffi),
                Vec2::new(3.0, 0.0),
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
    fn unrelated_entity_writes_do_not_dirty_clean_chain_2d() {
        let mut world = fresh_world();
        let clean = spawn_root(&mut world, local_at(7.0, 8.0));
        let unrelated = spawn_root(&mut world, LocalTransform2D::identity());
        world.propagate_transforms_2d();

        enter_world(&mut world, |_| {
            enter_deferred();
            begin_script_overlay();

            // Write to the UNRELATED root only.
            set_position(unrelated, 1000.0, 0.0);

            // The clean, unrelated entity must still read its live global.
            assert_vec2_eq(
                get_global_position(clean),
                Vec2::new(7.0, 8.0),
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
    fn overlay_parent_cycle_falls_back_to_live_2d() {
        let mut world = fresh_world();
        let a = spawn_root(&mut world, local_at(1.0, 0.0));
        let b = spawn_root(&mut world, local_at(2.0, 0.0));
        world.propagate_transforms_2d();
        let a_entity = acacia_core::Entity::from(a);
        let b_entity = acacia_core::Entity::from(b);

        enter_world(&mut world, |_| {
            enter_deferred();
            begin_script_overlay();

            // Forge a cycle directly in the parent overlay: A's parent is B, B's is A.
            crate::script_commands::overlay_record_parent(a_entity, Some(b_entity));
            crate::script_commands::overlay_record_parent(b_entity, Some(a_entity));

            // Must terminate (visited guard) and fall back to the live global.
            assert_vec2_eq(
                get_global_position(a),
                Vec2::new(1.0, 0.0),
                "cycle must fall back to A's live global, not hang",
            );
            assert_vec2_eq(
                get_global_position(b),
                Vec2::new(2.0, 0.0),
                "cycle must fall back to B's live global, not hang",
            );

            end_script_overlay();
            exit_deferred();
            let _ = take_commands();
        })
        .expect("no world is bound");
    }

    /// Non-deferred (editor) path is byte-identical: the world getters return the
    /// live `GlobalTransform2D` with no overlay involvement.
    #[test]
    fn non_deferred_world_reads_use_live_global_2d() {
        let mut world = fresh_world();
        let parent = world.spawn();
        world.add_component(parent, local_at(10.0, 0.0));
        world.add_component(parent, GlobalTransform2D::identity());
        let child = spawn_under(&mut world, parent, local_at(5.0, 0.0));
        world.propagate_transforms_2d();
        let live = *world.get_component::<GlobalTransform2D>(child).unwrap();

        enter_world(&mut world, |_| {
            // Deferred is OFF.
            assert_vec2_eq(
                get_global_position(FfiEntity::from(child)),
                live.position,
                "non-deferred world read must return the live global",
            );
        })
        .expect("no world is bound");
    }
}
