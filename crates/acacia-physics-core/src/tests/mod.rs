use crate::engine::{CheckJointKind, CheckShape, kind_field, shape_field};
use crate::*;
use acacia_core::engine::EntityBits;
use acacia_core::{CombineMode, Entity, Vector2, Vector3};
use acacia_ecs::component::Component;
use acacia_ecs::{FixedTimestep, PhysicsLayerMask};
use hashbrown::HashMap;

mod clone;
mod setters;

/// A bare number stands for a shape and a joint kind of the generic
/// components: a negative one is out of range.
impl CheckShape for f32 {
    fn check_shape(&self) -> Result<(), ColliderError> {
        shape_field(*self >= 0.0, "must not be negative")
    }
}

impl CheckJointKind for f32 {
    fn check_kind(&self) -> Result<(), JointError> {
        kind_field(*self >= 0.0, "must not be negative")
    }
}

#[test]
fn material_defaults_and_combine_rules() {
    let mat = PhysicsMaterial::default();
    assert_eq!(mat.friction, 0.5);
    assert_eq!(mat.restitution, 0.0);
    assert_eq!(mat.friction_combine, CombineMode::Average);
    assert_eq!(mat.restitution_combine, CombineMode::Average);

    assert!(
        (PhysicsMaterial::resolve(0.4, CombineMode::Average, 0.6, CombineMode::Average) - 0.5).abs() < f32::EPSILON
    );
    assert!(
        (PhysicsMaterial::resolve(0.5, CombineMode::Multiply, 0.4, CombineMode::Multiply) - 0.2).abs() < f32::EPSILON
    );
    assert!(
        (PhysicsMaterial::resolve(0.3, CombineMode::Minimum, 0.7, CombineMode::Minimum) - 0.3).abs() < f32::EPSILON
    );

    let a = PhysicsMaterial {
        friction: 0.2,
        friction_combine: CombineMode::Maximum,
        ..Default::default()
    };
    let b = PhysicsMaterial {
        friction: 0.8,
        friction_combine: CombineMode::Average,
        ..Default::default()
    };
    assert!((PhysicsMaterial::resolve_friction(&a, &b) - 0.8).abs() < f32::EPSILON);

    let json = serde_json::to_string(&a).unwrap();
    let back: PhysicsMaterial = serde_json::from_str(&json).unwrap();
    assert_eq!(a, back);
}

#[test]
fn joint_motor_and_component_names() {
    let motor = JointMotor::default();
    assert_eq!(motor.target_velocity, 0.0);
    assert_eq!(motor.max_force, f32::MAX);
    assert_eq!(Joint::<Vector2, ()>::name(), "Joint2D");
    assert_eq!(Joint::<Vector3, ()>::name(), "Joint3D");
    assert!(evaluate_joint_break(Some(10.0), None, 11.0, 0.0));
    assert!(evaluate_joint_break(None, Some(5.0), 0.0, 6.0));
    assert!(!evaluate_joint_break(Some(10.0), Some(5.0), 10.0, 5.0));
}

#[test]
fn character_controller_defaults_and_serde() {
    assert_eq!(CharacterController::<Vector2>::name(), "CharacterController2D");
    assert_eq!(CharacterController::<Vector3>::name(), "CharacterController3D");
    let mut cc = CharacterController::<Vector3>::default();
    update_character_controller_state(
        &mut cc,
        Vector3::ZERO,
        Vector3::ONE,
        CollisionFlags::BELOW,
        Some(Entity::new(42, 1)),
        Vector3::UNIT_Y,
    );
    assert!(cc.is_grounded());
    assert_eq!(cc.velocity(), Vector3::ONE);
    let json = serde_json::to_string(&cc).unwrap();
    let back: CharacterController<Vector3> = serde_json::from_str(&json).unwrap();
    assert!(!back.is_grounded());
    assert_eq!(back.ground_normal(), Vector3::ZERO);
    assert_eq!(back.velocity(), Vector3::ZERO);
    assert!(back.ground_entity().is_none());
}

#[test]
fn force_buffer_and_motion_buffer_reuse_capacity() {
    let mut fb = ForceBuffer::<Vector3, Vector3>::new();
    fb.reserve_capacity(4);
    let fb_cap = fb.capacity();
    let e = Entity::new(1, 1);
    fb.add_force(e, Vector3::UNIT_Y);
    fb.add_impulse(e, Vector3::UNIT_X);
    let drained: Vec<_> = fb.drain_entries().collect();
    assert_eq!(drained.len(), 2);
    assert_eq!(drained[0].entity(), e);
    assert!(fb.is_empty());
    assert_eq!(fb.capacity(), fb_cap);

    let mut mb = CharacterMotionBuffer::<Vector2>::new();
    mb.motions.reserve(4);
    mb.motion_map.reserve(4);
    let m_cap = mb.motions.capacity();
    let map_cap = mb.motion_map.capacity();
    let second = Entity::new(2, 1);
    mb.move_by(e, Vector2::UNIT_X);
    mb.move_by(e, Vector2::UNIT_Y);
    mb.move_by(second, -Vector2::UNIT_X);
    mb.aggregate_motions();
    assert_eq!(mb.motion_map.get(&e), Some(&(Vector2::UNIT_X + Vector2::UNIT_Y)));
    assert_eq!(mb.motion_map.get(&second), Some(&-Vector2::UNIT_X));
    assert_eq!(mb.motions.capacity(), m_cap);
    assert_eq!(mb.motion_map.capacity(), map_cap);
}

#[test]
fn sync_parent_chain_and_writeback_bits() {
    let e1 = Entity::new(1, 1);
    let e2 = Entity::new(2, 1);
    let e3 = Entity::new(3, 1);
    let mut parents = HashMap::new();
    parents.insert(e3, e2);
    parents.insert(e2, e1);
    let mut bodies = HashMap::new();
    bodies.insert(e1, 7u32);
    assert_eq!(
        resolve_owning_body_by(e3, &parents, |e| bodies.get(&e).copied()),
        Some((e1, 7u32))
    );

    // Cyclic hierarchy terminates cleanly within MAX_PARENT_CHAIN_DEPTH.
    parents.insert(e1, e3);
    assert_eq!(resolve_owning_body_by(e3, &parents, |_| None::<u32>), None);

    // Bit-exact comparison distinguishes -0.0 from 0.0.
    assert!(!f32_slice_bits_equal([-0.0, 1.0], [0.0, 1.0]));
    assert!(f32_slice_bits_equal([0.0, 1.0], [0.0, 1.0]));
}

#[test]
fn config_validation_and_fixed_update_delta() {
    assert!(validate_base_config(true, 1.0 / 60.0, 4, 1).is_ok());
    assert!(validate_base_config(false, 1.0 / 60.0, 4, 1).is_err());
    assert!(validate_base_config(true, 0.0, 4, 1).is_err());
    assert!(validate_base_config(true, 1.0 / 60.0, 0, 1).is_err());
    assert!(validate_base_config(true, 1.0 / 60.0, 4, 65).is_err());
    assert!(validate_positive_f32("max_velocity", 0.0).is_err());
    assert!(validate_non_negative_f32("linear_sleep_threshold", -0.1).is_err());

    let clock = FixedTimestep {
        fixed_delta_secs: 1.0 / 120.0,
        ..FixedTimestep::default()
    };
    let delta = fixed_update_delta("TestConfig", Ok(()), 1.0 / 60.0, Some(&clock));
    assert!((delta - 1.0 / 120.0).abs() < 1e-6);
}

struct MockFloorWorld {
    floor_top: f32,
    floor_entity: Entity,
}

impl CharacterWorldQuery<Vector2> for MockFloorWorld {
    fn depenetration(
        &self,
        _: &CharacterShape<Vector2>,
        _: Vector2,
        _: f32,
        _: PhysicsLayerMask,
        _: Option<Entity>,
    ) -> Vector2 {
        Vector2::ZERO
    }

    fn shape_cast(
        &self,
        shape: &CharacterShape<Vector2>,
        origin: Vector2,
        direction: Vector2,
        max_distance: f32,
        _: PhysicsLayerMask,
        _: Option<Entity>,
    ) -> Option<CharacterHit<Vector2>> {
        let half_ext_y = match *shape {
            CharacterShape::Capsule { half_height, radius } => half_height + radius,
            CharacterShape::Box { half_extents } => half_extents.y,
        };
        if direction.y < -0.5 {
            let bottom = origin.y - half_ext_y;
            let dist = bottom - self.floor_top;
            if dist >= 0.0 && dist <= max_distance {
                return Some(CharacterHit {
                    entity: self.floor_entity,
                    normal: Vector2::UNIT_Y,
                    distance: dist,
                });
            }
        }
        None
    }
}

#[test]
fn character_motion_does_not_snap_to_ground_while_rising() {
    let floor = Entity::new(10, 1);
    let world = MockFloorWorld {
        floor_top: 0.0,
        floor_entity: floor,
    };
    let controller = CharacterController::<Vector2>::default()
        .with_shape(CharacterShape::Box {
            half_extents: Vector2::splat(0.5),
        })
        .and_then(|controller| controller.with_skin_width(0.01))
        .and_then(|controller| controller.with_snap_to_ground(0.25))
        .unwrap();

    // Moving slightly upward must stay ungrounded instead of snapping back down.
    let (up_pos, up_flags, up_ground, _) = resolve_character_motion(
        &controller,
        Vector2::new(0.0, 0.55),
        Vector2::new(0.0, 0.05),
        &world,
        None,
    );
    assert!(!up_flags.contains(CollisionFlags::BELOW));
    assert!(up_ground.is_none());
    assert!(up_pos.y > 0.59);

    // Moving purely laterally still snaps down to the floor.
    let (lat_pos, lat_flags, lat_ground, _) = resolve_character_motion(
        &controller,
        Vector2::new(0.0, 0.6),
        Vector2::new(0.2, 0.0),
        &world,
        None,
    );
    assert!(lat_flags.contains(CollisionFlags::BELOW));
    assert_eq!(lat_ground, Some(floor));
    assert!(lat_pos.y < 0.6);
}

#[test]
fn collision_flags_bits_and_force_mode_add() {
    assert_eq!(CollisionFlags::NONE.bits(), 0);
    assert_eq!(CollisionFlags::SIDES.bits(), 1);
    assert_eq!(CollisionFlags::ABOVE.bits(), 2);
    assert_eq!(CollisionFlags::BELOW.bits(), 4);

    let mut flags = CollisionFlags::NONE;
    flags |= CollisionFlags::BELOW | CollisionFlags::SIDES;
    assert!(flags.contains(CollisionFlags::BELOW));
    assert!(flags.contains(CollisionFlags::SIDES));
    assert!(!flags.contains(CollisionFlags::ABOVE));

    let mut fb = ForceBuffer::<Vector2, f32>::new();
    let e = Entity::new(5, 1);
    fb.add_force(e, Vector2::UNIT_X);
    fb.add_impulse(e, Vector2::UNIT_Y);
    let entries = fb.drain();
    assert_eq!(entries.len(), 2);
    assert!(matches!(entries[0], ForceEntry::Force { .. }));
    assert!(matches!(entries[1], ForceEntry::Impulse { .. }));
}

#[test]
fn collider_binary_value_round_trip() {
    let collider = Collider::<Vector2, f32>::default()
        .with_shape(0.25)
        .unwrap()
        .with_filter(acacia_ecs::CollisionFilter::new(2, 6))
        .with_offset(Vector2::new(1.0, 2.0))
        .unwrap()
        .with_is_trigger(true)
        .with_friction(0.7)
        .unwrap()
        .with_restitution(0.4)
        .unwrap()
        .with_friction_combine(CombineMode::Maximum)
        .with_restitution_combine(CombineMode::Multiply)
        .with_density(2.5)
        .unwrap()
        .with_contact_skin(0.01)
        .unwrap();
    let value = acacia_binary::to_value(collider.clone()).expect("serialize");
    let back: Collider<Vector2, f32> = acacia_binary::from_value(value).expect("deserialize");
    assert_eq!(collider, back);
}

#[test]
fn collider_defaults_match_the_default_material() {
    let collider = Collider::<Vector3, f32>::default();
    let material = PhysicsMaterial::default();
    assert_eq!(collider.shape(), &0.0);
    assert!(!collider.is_trigger());
    assert_eq!(collider.friction(), material.friction);
    assert_eq!(collider.restitution(), material.restitution);
    assert_eq!(collider.friction_combine(), material.friction_combine);
    assert_eq!(collider.restitution_combine(), material.restitution_combine);
    assert_eq!(collider.filter(), acacia_ecs::CollisionFilter::default());
    assert_eq!(collider.offset(), Vector3::ZERO);
    assert_eq!(collider.density(), 1.0);
    assert_eq!(collider.contact_skin(), 0.0);
}

#[test]
fn collider_setters_write_what_the_getters_read() {
    let mut collider = Collider::<Vector3, f32>::default();
    collider.set_shape(3.0).unwrap();
    collider.set_is_trigger(true);
    collider.set_friction(0.2).unwrap();
    collider.set_restitution(0.9).unwrap();
    collider.set_friction_combine(CombineMode::Minimum);
    collider.set_restitution_combine(CombineMode::Maximum);
    collider.set_filter(acacia_ecs::CollisionFilter::new(4, 8));
    collider.set_offset(Vector3::ONE).unwrap();
    collider.set_density(4.0).unwrap();
    collider.set_contact_skin(0.05).unwrap();
    assert_eq!(collider.shape(), &3.0);
    assert!(collider.is_trigger());
    assert_eq!(collider.friction(), 0.2);
    assert_eq!(collider.restitution(), 0.9);
    assert_eq!(collider.friction_combine(), CombineMode::Minimum);
    assert_eq!(collider.restitution_combine(), CombineMode::Maximum);
    assert_eq!(collider.filter(), acacia_ecs::CollisionFilter::new(4, 8));
    assert_eq!(collider.offset(), Vector3::ONE);
    assert_eq!(collider.density(), 4.0);
    assert_eq!(collider.contact_skin(), 0.05);
}

#[test]
fn collider_and_joint_names_follow_the_dimension() {
    assert_eq!(<Collider<Vector2, f32> as Component>::name(), "Collider2D");
    assert_eq!(<Collider<Vector3, f32> as Component>::name(), "Collider3D");
    assert_eq!(<Joint<Vector2, f32> as Component>::name(), "Joint2D");
    assert_eq!(<Joint<Vector3, f32> as Component>::name(), "Joint3D");
    assert!(enableable::<Collider<Vector3, f32>>());
}

fn enableable<T: Component>() -> bool {
    T::ENABLEABLE
}

#[test]
fn joint_setters_write_what_the_getters_read_and_break_joint_breaks_it() {
    let a = Entity::new(1, 0);
    let b = Entity::new(2, 0);
    let mut joint = Joint::<Vector3, f32>::default();
    assert_eq!(joint.body_a(), Entity::PLACEHOLDER);
    assert_eq!(joint.body_b(), Entity::PLACEHOLDER);
    assert!(!joint.broken());
    joint.set_body_a(a);
    joint.set_body_b(b);
    joint.set_kind(2.0).unwrap();
    joint.set_anchor_a(Vector3::UNIT_X).unwrap();
    joint.set_anchor_b(Vector3::UNIT_Y).unwrap();
    joint.set_break_force(Some(5.0)).unwrap();
    joint.set_break_torque(Some(6.0)).unwrap();
    joint.set_enable_collision(true);
    assert_eq!(joint.body_a(), a);
    assert_eq!(joint.body_b(), b);
    assert_eq!(joint.kind(), &2.0);
    assert_eq!(joint.anchor_a(), Vector3::UNIT_X);
    assert_eq!(joint.anchor_b(), Vector3::UNIT_Y);
    assert_eq!(joint.break_force(), Some(5.0));
    assert_eq!(joint.break_torque(), Some(6.0));
    assert!(joint.enable_collision());
    crate::engine::break_joint(&mut joint);
    assert!(joint.broken());
}
