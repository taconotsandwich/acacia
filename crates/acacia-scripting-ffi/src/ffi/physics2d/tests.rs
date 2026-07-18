#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::World;
    use acacia_physics2d::components::{CharacterController2D, Joint2D, JointType2D};
    use acacia_physics2d::resources::ForceBuffer2D;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use acacia_scripting_core::script_commands::{
        begin_script_overlay, clear_world_commands, end_script_overlay, enter_deferred,
        exit_deferred, flush_world_commands, take_commands,
    };
    use acacia_scripting_core::FfiBool;

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<Rigidbody2D>("Rigidbody2D");
        world.register_component::<Collider2D>("Collider2D");
        world.register_component::<ColliderProps2D>("ColliderProps2D");
        world.register_component::<Layers2D>("Layers2D");
        world.register_component::<Joint2D>("Joint2D");
        world.register_component::<CharacterController2D>("CharacterController2D");
        world.insert_resource(ForceBuffer2D::default());
        world.insert_resource(PhysicsWorlds2D::from_backend_factory(
            std::sync::Arc::new(
                |_gravity: Vec2| -> Box<dyn acacia_physics2d::PhysicsBackend2D> {
                    Box::new(acacia_physics2d_rapier::RapierBackend2D::new())
                },
            ),
            Vec2::new(0.0, -9.81),
        ));
        world.insert_resource(CollisionMatrix2D::default());
        world.insert_resource(Physics2DConfig::default());
        world
    }

    fn reset_dispatch_state() {
        exit_deferred();
        end_script_overlay();
        let _ = take_commands();
        clear_world_commands();
    }

    fn query_2d() -> FfiPhysicsQuery2D {
        FfiPhysicsQuery2D {
            layer_mask: u32::MAX,
            trigger_mode: 0,
            has_ignore: 0,
            reserved0: 0,
            reserved1: 0,
            ignore_entity: 0,
        }
    }

    fn last_error() -> String {
        let mut buf = vec![0u8; 256];
        let len = unsafe {
            acacia_scripting_core::error_buffer::acacia_get_last_error(
                buf.as_mut_ptr(),
                buf.len() as i32,
            )
        };
        assert!(len > 0);
        String::from_utf8(buf[..len as usize - 1].to_vec()).unwrap()
    }

    #[test]
    fn ffi_rigidbody_2d_layout() {
        assert_eq!(std::mem::size_of::<FfiRigidbody2D>(), 28);
        assert_eq!(std::mem::align_of::<FfiRigidbody2D>(), 4);
    }

    #[test]
    fn ffi_collider_props_2d_layout() {
        assert_eq!(std::mem::size_of::<FfiColliderProps2D>(), 20);
        assert_eq!(std::mem::align_of::<FfiColliderProps2D>(), 4);
    }

    #[test]
    fn ffi_raycast_hit_2d_layout() {
        assert_eq!(std::mem::size_of::<FfiRaycastHit2D>(), 32);
        assert_eq!(std::mem::align_of::<FfiRaycastHit2D>(), 8);
    }

    #[test]
    fn ffi_physics_query_2d_layout() {
        assert_eq!(std::mem::size_of::<FfiPhysicsQuery2D>(), 16);
        assert_eq!(std::mem::align_of::<FfiPhysicsQuery2D>(), 8);
    }

    #[test]
    fn ffi_layers_2d_layout() {
        assert_eq!(std::mem::size_of::<FfiLayers2D>(), 4);
        assert_eq!(std::mem::align_of::<FfiLayers2D>(), 4);
    }

    #[test]
    fn ffi_bvec2_layout() {
        assert_eq!(std::mem::size_of::<FfiBVec2>(), 2);
        assert_eq!(std::mem::align_of::<FfiBVec2>(), 1);
    }

    #[test]
    fn raycast_null_out_returns_false() {
        let zero = FfiVec2 { x: 0.0, y: 0.0 };
        let result = unsafe {
            acacia_physics_2d_raycast(0, zero, zero, 1.0, query_2d(), std::ptr::null_mut())
        };
        assert_eq!(result, FfiBool::FALSE);
    }

    #[test]
    fn invalid_query_2d_values_set_last_error_and_return_empty() {
        let zero = FfiVec2 { x: 0.0, y: 0.0 };
        let dir = FfiVec2 { x: 1.0, y: 0.0 };
        let mut hit = FfiRaycastHit2D {
            point: zero,
            normal: zero,
            distance: 0.0,
            _padding: 0,
            entity: 0,
        };

        acacia_scripting_core::error_buffer::acacia_clear_error();
        let mut invalid_query = query_2d();
        invalid_query.trigger_mode = 255;
        let result =
            unsafe { acacia_physics_2d_raycast(0, zero, dir, 1.0, invalid_query, &mut hit) };
        assert_eq!(result, FfiBool::FALSE);
        assert!(last_error().contains("invalid QueryTriggerMode2D"));

        acacia_scripting_core::error_buffer::acacia_clear_error();
        invalid_query = query_2d();
        invalid_query.trigger_mode = 3;
        let result =
            unsafe { acacia_physics_2d_raycast(0, zero, dir, 1.0, invalid_query, &mut hit) };
        assert_eq!(result, FfiBool::FALSE);
        assert!(last_error().contains("not supported"));

        acacia_scripting_core::error_buffer::acacia_clear_error();
        let result = unsafe {
            acacia_physics_2d_shapecast_circle(0, zero, 0.0, 0.0, dir, 1.0, query_2d(), &mut hit)
        };
        assert_eq!(result, FfiBool::FALSE);
        assert!(last_error().contains("circlecast radius"));

        acacia_scripting_core::error_buffer::acacia_clear_error();
        let count = unsafe {
            acacia_physics_2d_overlap_box(
                0,
                zero,
                0.0,
                FfiVec2 {
                    x: 1.0,
                    y: f32::NAN,
                },
                query_2d(),
                std::ptr::null_mut(),
                0,
            )
        };
        assert_eq!(count, 0);
        assert!(last_error().contains("box half extents"));
    }

    #[test]
    fn collision_matrix_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let mut out: u8 = 0;
        assert_eq!(
            unsafe { acacia_collision_matrix_2d_get(1, 2, &mut out) },
            StatusCode::Ok
        );
        assert_eq!(out, 1);
        assert_eq!(acacia_collision_matrix_2d_disable(1, 2), StatusCode::Ok);
        assert_eq!(
            unsafe { acacia_collision_matrix_2d_get(1, 2, &mut out) },
            StatusCode::Ok
        );
        assert_eq!(out, 0);
        assert_eq!(acacia_collision_matrix_2d_enable(1, 2), StatusCode::Ok);
        assert_eq!(
            unsafe { acacia_collision_matrix_2d_get(1, 2, &mut out) },
            StatusCode::Ok
        );
        assert_eq!(out, 1);

        clear_world_ptr();
    }

    #[test]
    fn collision_matrix_layer_oob_invalid() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let mut out: u8 = 0;
        assert_eq!(
            unsafe { acacia_collision_matrix_2d_get(32, 0, &mut out) },
            StatusCode::InvalidArgument
        );
        clear_world_ptr();
    }

    #[test]
    fn collider_2d_set_then_get_type() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let e = acacia_scripting_core::ffi::entity::acacia_entity_create();

        let circle = FfiCircleCollider2D { radius: 2.0 };
        assert_eq!(
            unsafe { acacia_circle_collider_2d_set(e, &circle) },
            StatusCode::Ok
        );
        let mut disc: u8 = 255;
        assert_eq!(
            unsafe { acacia_collider_2d_get_type(e, &mut disc) },
            StatusCode::Ok
        );
        assert_eq!(disc, COLLIDER_2D_TYPE_CIRCLE);

        // Switching to Box.
        let bx = FfiBoxCollider2D {
            half_extents: FfiVec2 { x: 0.5, y: 0.5 },
        };
        assert_eq!(
            unsafe { acacia_box_collider_2d_set(e, &bx) },
            StatusCode::Ok
        );
        assert_eq!(
            unsafe { acacia_collider_2d_get_type(e, &mut disc) },
            StatusCode::Ok
        );
        assert_eq!(disc, COLLIDER_2D_TYPE_BOX);

        clear_world_ptr();
    }

    #[test]
    fn collider_props_2d_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let e = acacia_scripting_core::ffi::entity::acacia_entity_create();

        let p = FfiColliderProps2D {
            offset: FfiVec2 { x: 1.0, y: -2.0 },
            density: 3.0,
            contact_skin: 0.05,
            is_trigger: 1,
        };
        assert_eq!(
            unsafe { acacia_collider_props_2d_set(e, &p) },
            StatusCode::Ok
        );
        let mut out = p;
        out.density = 0.0;
        assert_eq!(
            unsafe { acacia_collider_props_2d_get(e, &mut out) },
            StatusCode::Ok
        );
        assert_eq!(out.offset.x, 1.0);
        assert_eq!(out.offset.y, -2.0);
        assert_eq!(out.density, 3.0);
        assert_eq!(out.contact_skin, 0.05);
        assert_eq!(out.is_trigger, 1);

        clear_world_ptr();
    }

    #[test]
    fn gravity_get_set_default_world() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let new_gravity = FfiVec2 { x: 0.0, y: -42.0 };
        assert_eq!(
            unsafe { acacia_physics_2d_set_gravity(0, &new_gravity) },
            StatusCode::Ok
        );
        let mut out = FfiVec2 { x: 0.0, y: 0.0 };
        assert_eq!(
            unsafe { acacia_physics_2d_get_gravity(0, &mut out) },
            StatusCode::Ok
        );
        assert_eq!(out.y, -42.0);

        clear_world_ptr();
    }

    #[test]
    fn layers_round_trip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let e = acacia_scripting_core::ffi::entity::acacia_entity_create();

        let layers = FfiLayers2D { bits: 0xdead_beef };
        assert_eq!(
            unsafe { acacia_entity_set_layers_2d(e, &layers) },
            StatusCode::Ok
        );
        let mut out = FfiLayers2D { bits: 0 };
        assert_eq!(
            unsafe { acacia_entity_get_layers_2d(e, &mut out) },
            StatusCode::Ok
        );
        assert_eq!(out.bits, 0xdead_beef);

        clear_world_ptr();
    }

    #[test]
    fn deferred_box_collider_2d_reads_through_and_flushes() {
        reset_dispatch_state();
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let e = Entity::from(entity);
        world.add_component(e, Collider2D::Circle { radius: 1.0 });

        enter_deferred();
        begin_script_overlay();

        let bx = FfiBoxCollider2D {
            half_extents: FfiVec2 { x: 3.0, y: 4.0 },
        };
        assert_eq!(
            unsafe { acacia_box_collider_2d_set(entity, &bx) },
            StatusCode::Ok
        );

        let mut disc = 0;
        assert_eq!(
            unsafe { acacia_collider_2d_get_type(entity, &mut disc) },
            StatusCode::Ok
        );
        assert_eq!(disc, COLLIDER_2D_TYPE_BOX);

        let mut out = FfiBoxCollider2D {
            half_extents: FfiVec2 { x: 0.0, y: 0.0 },
        };
        assert_eq!(
            unsafe { acacia_box_collider_2d_get(entity, &mut out) },
            StatusCode::Ok
        );
        assert_eq!(out.half_extents.x, 3.0);

        assert!(
            matches!(
                world.get_component::<Collider2D>(e),
                Some(Collider2D::Circle { .. })
            ),
            "deferred 2D collider write must not touch the live world before flush"
        );

        end_script_overlay();
        exit_deferred();
        flush_world_commands(&mut world);

        match world.get_component::<Collider2D>(e) {
            Some(Collider2D::Box { half_extents }) => assert_eq!(half_extents.x, 3.0),
            other => panic!("expected flushed 2D box collider, got {other:?}"),
        }

        reset_dispatch_state();
        clear_world_ptr();
    }

    #[test]
    fn deferred_layers_2d_reads_through_and_flushes() {
        reset_dispatch_state();
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let e = Entity::from(entity);
        world.add_component(e, Layers2D::from_bits(1));

        enter_deferred();
        begin_script_overlay();

        let layers = FfiLayers2D { bits: 0x10 };
        assert_eq!(
            unsafe { acacia_entity_set_layers_2d(entity, &layers) },
            StatusCode::Ok
        );

        let mut out = FfiLayers2D { bits: 0 };
        assert_eq!(
            unsafe { acacia_entity_get_layers_2d(entity, &mut out) },
            StatusCode::Ok
        );
        assert_eq!(out.bits, 0x10);
        assert_eq!(world.get_component::<Layers2D>(e).unwrap().bits, 1);

        end_script_overlay();
        exit_deferred();
        flush_world_commands(&mut world);

        assert_eq!(world.get_component::<Layers2D>(e).unwrap().bits, 0x10);

        reset_dispatch_state();
        clear_world_ptr();
    }

    #[test]
    fn deferred_joint_2d_reads_through_and_flushes() {
        reset_dispatch_state();
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);
        let entity = acacia_scripting_core::ffi::entity::acacia_entity_create();
        let e = Entity::from(entity);
        world.add_component(
            e,
            Joint2D {
                body_a: e,
                body_b: Entity::from(FfiEntity(0)),
                joint_type: JointType2D::Distance { max_distance: 1.0 },
                anchor_a: Vec2::ZERO,
                anchor_b: Vec2::ZERO,
                break_force: None,
                break_torque: None,
                enable_collision: false,
                broken: false,
            },
        );

        enter_deferred();
        begin_script_overlay();

        let joint = FfiJoint2D {
            connected_entity: 0,
            joint_type: JOINT_TYPE_2D_DISTANCE,
            anchor_a_x: 0.0,
            anchor_a_y: 0.0,
            anchor_b_x: 0.0,
            anchor_b_y: 0.0,
            axis_x: 1.0,
            axis_y: 0.0,
            min_limit: 0.0,
            max_limit: 7.0,
            stiffness: 0.0,
            damping: 0.0,
            max_force: f32::MAX,
            break_force: f32::MAX,
            break_torque: f32::MAX,
            enable_collision: 0,
            has_limits: 0,
            has_motor: 0,
        };
        assert_eq!(
            unsafe { acacia_joint_2d_set(entity, &joint) },
            StatusCode::Ok
        );

        let mut out = joint;
        out.max_limit = 0.0;
        assert_eq!(
            unsafe { acacia_joint_2d_get(entity, &mut out) },
            StatusCode::Ok
        );
        assert_eq!(out.max_limit, 7.0);

        match world.get_component::<Joint2D>(e) {
            Some(Joint2D {
                joint_type: JointType2D::Distance { max_distance },
                ..
            }) => assert_eq!(*max_distance, 1.0),
            other => panic!("expected live 2D distance joint before flush, got {other:?}"),
        }

        end_script_overlay();
        exit_deferred();
        flush_world_commands(&mut world);

        match world.get_component::<Joint2D>(e) {
            Some(Joint2D {
                joint_type: JointType2D::Distance { max_distance },
                body_a,
                ..
            }) => {
                assert_eq!(*max_distance, 7.0);
                assert_eq!(*body_a, e);
            }
            other => panic!("expected flushed 2D distance joint, got {other:?}"),
        }

        reset_dispatch_state();
        clear_world_ptr();
    }

    #[test]
    fn joint_2d_set_rejects_invalid_ffi_values_before_world_lookup() {
        clear_world_ptr();
        let entity = FfiEntity(1);
        let mut joint = FfiJoint2D {
            connected_entity: 0,
            joint_type: JOINT_TYPE_2D_DISTANCE,
            anchor_a_x: 0.0,
            anchor_a_y: 0.0,
            anchor_b_x: 0.0,
            anchor_b_y: 0.0,
            axis_x: 1.0,
            axis_y: 0.0,
            min_limit: 0.0,
            max_limit: 7.0,
            stiffness: 0.0,
            damping: 0.0,
            max_force: f32::MAX,
            break_force: f32::MAX,
            break_torque: f32::MAX,
            enable_collision: 0,
            has_limits: 0,
            has_motor: 0,
        };

        joint.joint_type = 255;
        assert_eq!(
            unsafe { acacia_joint_2d_set(entity, &joint) },
            StatusCode::InvalidArgument
        );

        joint.joint_type = JOINT_TYPE_2D_PRISMATIC;
        joint.axis_x = 0.0;
        joint.axis_y = 0.0;
        assert_eq!(
            unsafe { acacia_joint_2d_set(entity, &joint) },
            StatusCode::InvalidArgument
        );
    }
}
