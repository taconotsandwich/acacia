//! Unit and fixed-step coupling tests for [`RagdollMapping2D`].

use acacia_core::engine::EntityBits;
use acacia_core::engine::ToGlam;
use std::any::Any;
use std::collections::HashMap;
use std::f32::consts::FRAC_PI_2;
use std::sync::{Arc, Mutex};

use acacia_animation_core::{AnimationUpdateMode, RagdollPhase};
use acacia_app::App;
use acacia_binary::{Table, Value};
use acacia_core::{BodyType, Entity, Vector2};
use acacia_ecs::change_detection::ChangeReader;
use acacia_ecs::component::MapEntities;
use acacia_ecs::{Active, Changed, FixedTimestep, FrameExecution, Phase, Transform2D, World, WorldTransform2D};
use acacia_node::{NodeComponent, NodeComponentRegistry};
use acacia_physics_core::PhysicsLiveEntities;
use acacia_physics2d::backend::PhysicsBackend2D;
use acacia_physics2d::{
    Collider2D, ColliderShape2D, CollisionEvent2D, ForceEntry2D, Joint2D, PhysicsHit2D, PhysicsOverlap2D,
    PhysicsQueryFilter2D, PhysicsWorlds2D, Rigidbody2D, TriggerEvent2D, WorldId2D,
};

use crate::AnimationPlugin2D;
use crate::node_descriptors::register_ragdoll_mapping_2d_descriptor;
use crate::physics_sync::{RagdollBoneEntry2D, RagdollError2D, RagdollMapping2D, RagdollMode2D};
use crate::skeletal_animator::{Animator2D, capture_2d};

use super::{make_two_bone_skeleton_with_attachments, tick_app};

#[derive(Clone, Default)]
struct MockBody {
    body_type: BodyType,
    pos: Vector2,
    angle: f32,
    next_kinematic_pos: Option<Vector2>,
    next_kinematic_angle: Option<f32>,
}

#[derive(Clone, Default)]
struct MockState {
    bodies: HashMap<Entity, MockBody>,
    dynamic_overrides: HashMap<Entity, (Vector2, f32)>,
}

#[derive(Default)]
struct MockPhysicsBackend2D {
    state: Arc<Mutex<MockState>>,
    collisions: Vec<CollisionEvent2D>,
    triggers: Vec<TriggerEvent2D>,
}

impl MockPhysicsBackend2D {
    fn new(state: Arc<Mutex<MockState>>) -> Self {
        Self {
            state,
            collisions: Vec::new(),
            triggers: Vec::new(),
        }
    }
}

impl PhysicsBackend2D for MockPhysicsBackend2D {
    fn sync_entity(
        &mut self,
        entity: Entity,
        rb: &Rigidbody2D,
        global_pos: Vector2,
        global_rot: f32,
        _collider: Option<&Collider2D>,
    ) {
        let mut s = self.state.lock().unwrap();
        let entry = s.bodies.entry(entity).or_default();
        entry.body_type = rb.body_type();
        entry.pos = global_pos;
        entry.angle = global_rot;
    }

    fn rebuild_collider(&mut self, _: Entity, _: &Collider2D) {}
    fn sync_child_collider(&mut self, _: Entity, _: Entity, _: &Collider2D, _: Vector2, _: f32) {}
    fn remove_body(&mut self, entity: Entity) {
        self.state.lock().unwrap().bodies.remove(&entity);
    }
    fn cleanup_dead(&mut self, _: &PhysicsLiveEntities) {}
    fn has_body(&self, entity: Entity) -> bool {
        self.state.lock().unwrap().bodies.contains_key(&entity)
    }
    fn has_collider(&self, _: Entity) -> bool {
        false
    }
    fn has_joint(&self, _: Entity) -> bool {
        false
    }
    fn body_count(&self) -> usize {
        self.state.lock().unwrap().bodies.len()
    }
    fn collider_count(&self) -> usize {
        0
    }
    fn joint_count(&self) -> usize {
        0
    }
    fn linear_velocity(&self, _: Entity) -> Option<Vector2> {
        Some(Vector2::ZERO)
    }
    fn angular_velocity(&self, _: Entity) -> Option<f32> {
        Some(0.0)
    }
    fn set_linear_velocity(&mut self, _: Entity, _: Vector2) {}
    fn set_angular_velocity(&mut self, _: Entity, _: f32) {}
    fn wake_up(&mut self, _: Entity) {}

    fn move_position(&mut self, entity: Entity, target: Vector2) {
        let mut s = self.state.lock().unwrap();
        if let Some(body) = s.bodies.get_mut(&entity)
            && body.body_type == BodyType::Kinematic
        {
            body.next_kinematic_pos = Some(target);
        }
    }

    fn move_rotation(&mut self, entity: Entity, target: f32) {
        let mut s = self.state.lock().unwrap();
        if let Some(body) = s.bodies.get_mut(&entity)
            && body.body_type == BodyType::Kinematic
        {
            body.next_kinematic_angle = Some(target);
        }
    }

    fn tracked_entities(&self) -> Vec<Entity> {
        self.state.lock().unwrap().bodies.keys().copied().collect()
    }
    fn apply_force_entry(&mut self, _: &ForceEntry2D) {}

    fn step(&mut self, _: f32, _: Vector2) {
        let mut s = self.state.lock().unwrap();
        let overrides = s.dynamic_overrides.clone();
        for (entity, body) in &mut s.bodies {
            match body.body_type {
                BodyType::Kinematic => {
                    if let Some(p) = body.next_kinematic_pos.take() {
                        body.pos = p;
                    }
                    if let Some(a) = body.next_kinematic_angle.take() {
                        body.angle = a;
                    }
                }
                BodyType::Dynamic => {
                    if let Some(&(p, a)) = overrides.get(entity) {
                        body.pos = p;
                        body.angle = a;
                    }
                }
                BodyType::Static => {}
            }
        }
    }

    fn sync_joint(&mut self, _: Entity, _: Entity, _: Entity, _: &Joint2D) {}
    fn joint_break_magnitudes(&self, _: Entity, _: f32) -> Option<(f32, f32)> {
        None
    }
    fn remove_joint(&mut self, _: Entity) {}
    fn body_pose(&self, entity: Entity) -> Option<(Vector2, f32)> {
        self.state.lock().unwrap().bodies.get(&entity).map(|b| (b.pos, b.angle))
    }
    fn drain_collision_events(&mut self) -> Vec<CollisionEvent2D> {
        Vec::new()
    }
    fn drain_collision_events_iter(&mut self) -> std::vec::Drain<'_, CollisionEvent2D> {
        self.collisions.drain(..)
    }
    fn collision_events(&self) -> &[CollisionEvent2D] {
        &[]
    }
    fn drain_trigger_events(&mut self) -> Vec<TriggerEvent2D> {
        Vec::new()
    }
    fn drain_trigger_events_iter(&mut self) -> std::vec::Drain<'_, TriggerEvent2D> {
        self.triggers.drain(..)
    }
    fn trigger_events(&self) -> &[TriggerEvent2D] {
        &[]
    }
    fn raycast(&self, _: Vector2, _: Vector2, _: f32, _: PhysicsQueryFilter2D) -> Option<PhysicsHit2D> {
        None
    }
    fn raycast_all(&self, _: Vector2, _: Vector2, _: f32, _: PhysicsQueryFilter2D) -> Vec<PhysicsHit2D> {
        Vec::new()
    }
    fn shape_cast(
        &self,
        _: &ColliderShape2D,
        _: Vector2,
        _: f32,
        _: Vector2,
        _: f32,
        _: PhysicsQueryFilter2D,
    ) -> Option<PhysicsHit2D> {
        None
    }
    fn depenetration(&self, _: &ColliderShape2D, _: Vector2, _: f32, _: f32, _: PhysicsQueryFilter2D) -> Vector2 {
        Vector2::ZERO
    }
    fn overlap_circle(&self, _: Vector2, _: f32, _: PhysicsQueryFilter2D) -> Vec<PhysicsOverlap2D> {
        Vec::new()
    }
    fn overlap_box(&self, _: Vector2, _: Vector2, _: f32, _: PhysicsQueryFilter2D) -> Vec<PhysicsOverlap2D> {
        Vec::new()
    }
    fn point_inside(&self, _: Vector2, _: PhysicsQueryFilter2D) -> Vec<PhysicsOverlap2D> {
        Vec::new()
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
}

fn setup_ragdoll_app() -> (App, Arc<Mutex<MockState>>) {
    let mut app = App::new();
    app.add_plugin(AnimationPlugin2D);
    app.add_resource(acacia_app::engine::TimeState::new().into_time());
    app.add_resource(FixedTimestep::with_fixed_delta(0.1));
    app.world.register_component::<Transform2D>("Transform2D");
    app.world.register_component::<acacia_ecs::Parent>("Parent");
    app.world
        .register_component::<acacia_physics2d::PrevWorldTransform2D>("PrevWorldTransform2D");
    app.add_resource(acacia_physics2d::PhysicsSyncScratch2D::default());
    app.add_resource(acacia_physics2d::resources::PhysicsParentTransformCache2D::default());
    app.add_resource(acacia_physics2d::resources::PhysicsRoutingCache2D::default());
    app.add_resource(acacia_physics2d::ForceBuffer2D::default());
    app.add_resource(acacia_physics2d::PhysicsSettings2D::default());

    let state = Arc::new(Mutex::new(MockState::default()));
    let state_for_factory = state.clone();
    let mut worlds = PhysicsWorlds2D::from_backend_factory(
        Arc::new(move |_| Box::new(MockPhysicsBackend2D::new(state_for_factory.clone()))),
        Vector2::new(0.0, -9.81),
    );
    worlds.get_or_default(WorldId2D(0));
    app.add_resource(worlds);

    app.schedule
        .add_system_to_set(Phase::FixedUpdate, "PhysicsSync2D", acacia_physics2d::physics_sync_2d);
    app.schedule
        .add_system_to_set(Phase::FixedUpdate, "PhysicsStep2D", acacia_physics2d::physics_step_2d);
    app.schedule.add_system_to_set(
        Phase::FixedUpdate,
        "PhysicsParentTransformCache2D",
        acacia_physics2d::systems::cache_parent_transforms_2d,
    );
    app.schedule.add_system_to_set(
        Phase::FixedUpdate,
        "PhysicsWriteback2D",
        acacia_physics2d::physics_writeback_2d,
    );
    app.schedule
        .configure_set_order(Phase::FixedUpdate, "PhysicsSync2D", "PhysicsStep2D");
    app.schedule
        .configure_set_order(Phase::FixedUpdate, "PhysicsStep2D", "PhysicsParentTransformCache2D");
    app.schedule.configure_set_order(
        Phase::FixedUpdate,
        "PhysicsParentTransformCache2D",
        "PhysicsWriteback2D",
    );

    (app, state)
}

#[test]
fn ragdoll_mapping_2d_descriptor_round_trips_entity_ref_rows_and_map_entities() {
    let mut world = World::new();
    world.register_component::<RagdollMapping2D>("RagdollMapping2D");
    let mut registry = NodeComponentRegistry::new();
    register_ragdoll_mapping_2d_descriptor(&mut registry);

    let body_a = world.spawn();
    let body_b = world.spawn();
    let _id_a = world.assign_id(body_a);
    let _id_b = world.assign_id(body_b);

    let holder = world.spawn();
    let mapping = RagdollMapping2D::default()
        .with_mode(RagdollMode2D::Ragdoll)
        .with_blend_duration(0.4)
        .with_recovery_root_bone("root")
        .with_bones(vec![
            RagdollBoneEntry2D::new("root", Some(body_a)).with_physics_weight(1.0),
            RagdollBoneEntry2D::new("hand", Some(body_b)).with_physics_weight(0.5),
        ]);
    world.add_component(holder, mapping.clone());

    let reg = registry.get_by_name(RagdollMapping2D::COMPONENT_NAME).unwrap();
    let encoded = (reg.serialize_fn.as_ref().unwrap())(&world, holder).unwrap().unwrap();
    let loaded = world.spawn();
    (reg.deserialize_fn)(&mut world, loaded, &encoded).unwrap();
    {
        let decoded = world.get_component::<RagdollMapping2D>(loaded).unwrap();
        assert_eq!(decoded.mode(), RagdollMode2D::Ragdoll);
        assert_eq!(decoded.blend_duration(), 0.4);
        assert_eq!(decoded.recovery_root_bone(), "root");
        assert_eq!(decoded.bones(), mapping.bones());
    }

    let mut bad_dur = Table::new();
    bad_dur.insert("BlendDuration".into(), Value::Float(-0.5));
    let e_bad = world.spawn();
    assert!((reg.deserialize_fn)(&mut world, e_bad, &Value::Table(bad_dur)).is_err());

    let mut bad_row = Table::new();
    bad_row.insert("BoneName".into(), Value::String("root".into()));
    bad_row.insert("PhysicsWeight".into(), Value::Float(1.5));
    let mut bad_rows = Table::new();
    bad_rows.insert("Bones".into(), Value::Array(vec![Value::Table(bad_row)]));
    let e_bad_w = world.spawn();
    assert!((reg.deserialize_fn)(&mut world, e_bad_w, &Value::Table(bad_rows)).is_err());

    let cloned_a = world.spawn();
    let mut remapped = mapping;
    remapped.map_entities(&|e| if e == body_a { cloned_a } else { e });
    assert_eq!(remapped.bones()[0].body_entity, Some(cloned_a));
    assert_eq!(remapped.bones()[1].body_entity, Some(body_b));
}

#[test]
fn ragdoll_mapping_2d_validates_all_error_conditions() {
    let (_, skel_handle) = make_two_bone_skeleton_with_attachments();
    let skel = skel_handle.get().unwrap();
    let b1 = Entity::new(1, 0);
    let b2 = Entity::new(2, 0);

    assert_eq!(
        RagdollMapping2D::default().validate(&skel),
        Err(RagdollError2D::EmptyMapping)
    );
    assert_eq!(
        RagdollMapping2D::default()
            .with_bones(vec![RagdollBoneEntry2D::new("nope", Some(b1))])
            .validate(&skel),
        Err(RagdollError2D::UnknownBone("nope".into()))
    );
    assert_eq!(
        RagdollMapping2D::default()
            .with_bones(vec![
                RagdollBoneEntry2D::new("root", Some(b1)),
                RagdollBoneEntry2D::new("root", Some(b2)),
            ])
            .validate(&skel),
        Err(RagdollError2D::DuplicateBone("root".into()))
    );
    assert_eq!(
        RagdollMapping2D::default()
            .with_bones(vec![RagdollBoneEntry2D::new("root", None)])
            .validate(&skel),
        Err(RagdollError2D::MissingBody("root".into()))
    );
    assert_eq!(
        RagdollMapping2D::default()
            .with_bones(vec![
                RagdollBoneEntry2D::new("root", Some(b1)),
                RagdollBoneEntry2D::new("hand", Some(b1)),
            ])
            .validate(&skel),
        Err(RagdollError2D::DuplicateBody(b1))
    );
    assert_eq!(
        RagdollMapping2D::default()
            .with_bones(vec![RagdollBoneEntry2D::new("root", Some(b1)).with_physics_weight(1.2)])
            .validate(&skel),
        Err(RagdollError2D::InvalidPhysicsWeight("root".into()))
    );
    assert_eq!(
        RagdollMapping2D::default()
            .with_recovery_root_bone("hand")
            .with_bones(vec![RagdollBoneEntry2D::new("root", Some(b1))])
            .validate(&skel),
        Err(RagdollError2D::InvalidRecoveryRoot("hand".into()))
    );
    assert!(
        RagdollMapping2D::default()
            .with_recovery_root_bone("root")
            .with_bones(vec![RagdollBoneEntry2D::new("root", Some(b1))])
            .validate(&skel)
            .is_ok()
    );
}

#[test]
fn ragdoll_2d_animated_kinematic_to_dynamic_handoff_and_blend_back_recovery() {
    let (mut app, mock_state) = setup_ragdoll_app();
    let (_, skel_handle) = make_two_bone_skeleton_with_attachments();

    let controller = app.world.spawn();
    let mut anim = Animator2D::new(skel_handle);
    anim.set_auto_play(false);
    anim.set_update_mode(AnimationUpdateMode::Fixed);
    app.world.add_component(controller, anim);
    app.world.add_component(controller, Transform2D::identity());
    app.world.add_component(controller, WorldTransform2D::identity());

    let root_body = app.world.spawn();
    app.world
        .add_component(root_body, Rigidbody2D::default().with_body_type(BodyType::Kinematic));
    app.world.add_component(root_body, Transform2D::identity());
    app.world.add_component(root_body, WorldTransform2D::identity());

    let hand_body = app.world.spawn();
    app.world
        .add_component(hand_body, Rigidbody2D::default().with_body_type(BodyType::Kinematic));
    app.world.add_component(
        hand_body,
        Transform2D::identity().with_local_position(Vector2::new(10.0, 0.0)),
    );
    app.world.add_component(
        hand_body,
        acacia_ecs::engine::world_transform_2d(Vector2::new(10.0, 0.0).to_glam(), 0.0, Vector2::ONE.to_glam()),
    );

    let mapping = RagdollMapping2D::default()
        .with_mode(RagdollMode2D::Animated)
        .with_blend_duration(0.2)
        .with_recovery_root_bone("root")
        .with_bones(vec![
            RagdollBoneEntry2D::new("root", Some(root_body)).with_physics_weight(1.0),
            RagdollBoneEntry2D::new("hand", Some(hand_body)).with_physics_weight(1.0),
        ]);
    app.world.add_component(controller, mapping);

    tick_app(&mut app, 0.1, FrameExecution::UpdateOnly);
    assert_eq!(
        app.world.get_component::<RagdollMapping2D>(controller).unwrap().phase(),
        RagdollPhase::Animated
    );
    assert_eq!(
        app.world.get_component::<Rigidbody2D>(hand_body).unwrap().body_type(),
        BodyType::Kinematic
    );
    assert_eq!(
        mock_state.lock().unwrap().bodies.get(&hand_body).map(|b| b.pos),
        Some(Vector2::new(10.0, 0.0))
    );

    let mut rb_reader = ChangeReader::from_cursor(app.world.change_cursor());
    let mut map_reader = ChangeReader::from_cursor(app.world.change_cursor());
    tick_app(&mut app, 0.1, FrameExecution::UpdateOnly);
    let mut dirty_rb = Vec::new();
    app.world
        .query_each_tracked::<Entity, Active, Changed<Rigidbody2D>>(&mut rb_reader, |e| dirty_rb.push(e));
    let mut dirty_map = Vec::new();
    app.world
        .query_each_tracked::<Entity, Active, Changed<RagdollMapping2D>>(&mut map_reader, |e| dirty_map.push(e));
    assert!(dirty_rb.is_empty(), "steady Animated dirtied Rigidbody2D: {dirty_rb:?}");
    assert!(
        dirty_map.is_empty(),
        "steady Animated dirtied RagdollMapping2D: {dirty_map:?}"
    );

    {
        let mut s = mock_state.lock().unwrap();
        s.dynamic_overrides.insert(root_body, (Vector2::new(5.0, -3.0), 0.0));
        s.dynamic_overrides
            .insert(hand_body, (Vector2::new(15.0, 2.0), FRAC_PI_2));
    }
    app.world
        .get_component_mut::<RagdollMapping2D>(controller)
        .unwrap()
        .set_mode(RagdollMode2D::Ragdoll);

    tick_app(&mut app, 0.1, FrameExecution::UpdateOnly);

    assert_eq!(
        app.world.get_component::<RagdollMapping2D>(controller).unwrap().phase(),
        RagdollPhase::Simulated
    );
    assert_eq!(
        app.world.get_component::<Rigidbody2D>(root_body).unwrap().body_type(),
        BodyType::Dynamic
    );
    assert_eq!(
        app.world.get_component::<Rigidbody2D>(hand_body).unwrap().body_type(),
        BodyType::Dynamic
    );
    {
        let anim = app.world.get_component::<Animator2D>(controller).unwrap();
        let pose = anim.pose();
        let root_pos = pose.bone_world_affine(0).unwrap().translation;
        let hand_pos = pose.bone_world_affine(1).unwrap().translation;
        let finger_pos = pose.bone_world_affine(2).unwrap().translation;
        assert!(
            (root_pos - Vector2::new(5.0, -3.0).to_glam()).length() < 1e-3,
            "root={root_pos:?}"
        );
        assert!(
            (hand_pos - Vector2::new(15.0, 2.0).to_glam()).length() < 1e-3,
            "hand={hand_pos:?}"
        );
        assert!(
            (finger_pos - Vector2::new(15.0, 7.0).to_glam()).length() < 1e-3,
            "finger={finger_pos:?}"
        );
    }

    app.world
        .get_component_mut::<RagdollMapping2D>(controller)
        .unwrap()
        .set_mode(RagdollMode2D::Animated);
    tick_app(&mut app, 0.1, FrameExecution::UpdateOnly);
    {
        let m = app.world.get_component::<RagdollMapping2D>(controller).unwrap();
        assert_eq!(m.phase(), RagdollPhase::Recovering);
        assert!((m.blend_weight() - 0.5).abs() < 1e-4);
        let ctrl_pos = app
            .world
            .get_component::<WorldTransform2D>(controller)
            .unwrap()
            .position();
        assert!(
            (ctrl_pos - Vector2::new(5.0, -3.0)).length() < 1e-3,
            "ctrl_pos={ctrl_pos:?}"
        );
    }

    tick_app(&mut app, 0.1, FrameExecution::UpdateOnly);
    assert_eq!(
        app.world.get_component::<RagdollMapping2D>(controller).unwrap().phase(),
        RagdollPhase::Animated
    );
    assert_eq!(
        app.world.get_component::<Rigidbody2D>(root_body).unwrap().body_type(),
        BodyType::Kinematic
    );
    assert_eq!(
        app.world.get_component::<Rigidbody2D>(hand_body).unwrap().body_type(),
        BodyType::Kinematic
    );
}

#[test]
fn ragdoll_2d_conflicting_body_owners_drive_neither_controller() {
    let (mut app, _) = setup_ragdoll_app();
    let (_, skel_handle) = make_two_bone_skeleton_with_attachments();

    let shared_body = app.world.spawn();
    app.world
        .add_component(shared_body, Rigidbody2D::default().with_body_type(BodyType::Kinematic));
    app.world.add_component(shared_body, Transform2D::identity());
    app.world.add_component(shared_body, WorldTransform2D::identity());

    let mut controllers = Vec::new();
    for _ in 0..2 {
        let c = app.world.spawn();
        let mut anim = Animator2D::new(skel_handle.clone());
        anim.set_auto_play(false);
        anim.set_update_mode(AnimationUpdateMode::Fixed);
        app.world.add_component(c, anim);
        app.world.add_component(c, Transform2D::identity());
        app.world.add_component(c, WorldTransform2D::identity());
        app.world.add_component(
            c,
            RagdollMapping2D::default()
                .with_mode(RagdollMode2D::Ragdoll)
                .with_bones(vec![RagdollBoneEntry2D::new("root", Some(shared_body))]),
        );
        controllers.push(c);
    }

    tick_app(&mut app, 0.1, FrameExecution::UpdateOnly);
    tick_app(&mut app, 0.1, FrameExecution::UpdateOnly);

    assert_eq!(
        app.world.get_component::<Rigidbody2D>(shared_body).unwrap().body_type(),
        BodyType::Kinematic,
        "shared body owned by two controllers must never be switched to Dynamic"
    );
    for c in controllers {
        assert_eq!(
            app.world.get_component::<RagdollMapping2D>(c).unwrap().phase(),
            RagdollPhase::Animated
        );
    }
}

#[test]
fn ragdoll_2d_checkpoint_capture_and_restore_preserves_state_and_enablement() {
    let (mut app, _) = setup_ragdoll_app();
    let (_, skel_handle) = make_two_bone_skeleton_with_attachments();

    let controller = app.world.spawn();
    let mut anim = Animator2D::new(skel_handle);
    anim.set_auto_play(false);
    anim.set_update_mode(AnimationUpdateMode::Fixed);
    app.world.add_component(controller, anim);
    app.world.add_component(controller, Transform2D::identity());
    app.world.add_component(controller, WorldTransform2D::identity());

    let root_body = app.world.spawn();
    app.world
        .add_component(root_body, Rigidbody2D::default().with_body_type(BodyType::Kinematic));
    app.world.add_component(root_body, Transform2D::identity());
    app.world.add_component(root_body, WorldTransform2D::identity());

    app.world.add_component(
        controller,
        RagdollMapping2D::default()
            .with_mode(RagdollMode2D::Animated)
            .with_blend_duration(0.25)
            .with_recovery_root_bone("root")
            .with_bones(vec![RagdollBoneEntry2D::new("root", Some(root_body))]),
    );

    tick_app(&mut app, 0.1, FrameExecution::UpdateOnly);
    let mut captured = capture_2d(&app.world, controller).expect("capture succeeds");

    app.world
        .get_component_mut::<RagdollMapping2D>(controller)
        .unwrap()
        .set_mode(RagdollMode2D::Ragdoll);
    app.world.set_component_enabled::<RagdollMapping2D>(controller, false);

    captured.restore(&mut app.world).expect("restore succeeds");
    assert!(
        app.world
            .query_one::<&RagdollMapping2D, Active, ()>(controller)
            .is_some()
    );
    let restored = app.world.get_component::<RagdollMapping2D>(controller).unwrap();
    assert_eq!(restored.mode(), RagdollMode2D::Animated);
    assert_eq!(restored.phase(), RagdollPhase::Animated);
    assert!(restored.has_body_placements());
}
