mod transformless_parent_read_through_tests_2d {
    //! A parent with no 2D transform (a general node) leaves its 2D child a
    //! transform root, so the same-frame world read stops there, as
    //! propagation does.

    use super::*;
    use crate::ffi::world_ptr::enter_world;
    use crate::script_commands::{
        begin_script_overlay, end_script_overlay, enter_deferred, exit_deferred, take_commands,
    };
    use acacia_ecs::hierarchy::{Children, Parent};
    use acacia_ecs::world::World;
    use glam::Vec2;

    fn at(x: f32, y: f32) -> LocalTransform2D {
        LocalTransform2D {
            position: Vec2::new(x, y),
            rotation: 0.0,
            scale: Vec2::ONE,
        }
    }

    /// A same-frame move of a 2D node above the transformless parent does not
    /// reach the child's world read.
    #[test]
    fn world_read_stops_at_a_transformless_parent_2d() {
        exit_deferred();
        let _ = take_commands();
        end_script_overlay();
        let mut world = World::new();
        world.register_component::<LocalTransform2D>("LocalTransform2D");
        world.register_component::<GlobalTransform2D>("GlobalTransform2D");
        world.register_component::<Parent>("Parent");
        world.register_component::<Children>("Children");
        let top = world.spawn();
        world.add_component(top, at(10.0, 0.0));
        world.add_component(top, GlobalTransform2D::identity());
        let general = world.spawn();
        world.set_parent(general, top);
        let child = world.spawn();
        world.add_component(child, at(3.0, 4.0));
        world.add_component(child, GlobalTransform2D::identity());
        world.set_parent(child, general);
        world.propagate_transforms_2d();

        let (read, status) = enter_world(&mut world, |_| {
            enter_deferred();
            begin_script_overlay();
            let moved = FfiVec2 { x: 50.0, y: 0.0 };
            let status = acacia_entity_set_position_2d(FfiEntity::from(top), Some(&moved));
            assert_eq!(status, StatusCode::Ok);
            let mut read = std::mem::MaybeUninit::uninit();
            let status =
                acacia_entity_get_global_position_2d(FfiEntity::from(child), Some(&mut read));
            end_script_overlay();
            exit_deferred();
            let _ = take_commands();
            (read, status)
        })
        .expect("no world is bound");

        assert_eq!(status, StatusCode::Ok);
        // SAFETY: the export returned Ok, so it wrote the slot.
        let read: FfiVec2 = unsafe { read.assume_init() };
        let read = Vec2::new(read.x, read.y);
        assert!(
            read.abs_diff_eq(Vec2::new(3.0, 4.0), 1e-5),
            "the child of a transformless parent reads its own local as world, got {read:?}"
        );
    }
}
