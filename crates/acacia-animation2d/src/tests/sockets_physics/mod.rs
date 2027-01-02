//! Unit and schedule integration tests for 2D skeletal sockets
//! ([`SocketAttachment2D`]), transform animation targets
//! ([`TransformAnimationTarget2D`]), deformed polygon colliders
//! ([`SkeletonCollider`]), and 2D ragdoll coupling ([`RagdollMapping2D`]).

use acacia_core::engine::ToGlam;
#[cfg(feature = "physics-2d")]
use acacia_core::engine::ToScript;
use std::f32::consts::FRAC_PI_2;

#[cfg(feature = "physics-2d")]
use acacia_animation_core::LoopMode;
use acacia_app::App;
use acacia_binary::{Table, Value};
use acacia_core::{Asset, AssetId, Color, Entity, NodePose2D, Vector2};
use acacia_ecs::change_detection::ChangeReader;
use acacia_ecs::engine::WorldPlacedComponents;
use acacia_ecs::{Active, Changed, FixedTimestep, FrameExecution, Parent, Transform2D, World, WorldTransform2D};
use acacia_loader::Handle;
use acacia_node::{NodeComponent, NodeComponentRegistry};
use glam::Vec2;

use crate::AnimationPlugin2D;
use crate::node_descriptors::{
    register_animation_2d_node_descriptors, register_skeleton_collider_descriptor,
    register_socket_attachment_2d_descriptor, register_transform_animation_target_2d_descriptor,
};
use crate::physics_sync::SkeletonCollider;
use crate::skeletal_animator::Animator2D;
use crate::skeleton::{
    Attachment2D, BoneData2D, BoneInheritMode, BonePose2D, BoundingBoxAttachment2D, PointAttachment2D,
    SKELETON2D_FORMAT_VERSION, Skeleton2D, SlotBlendMode, SlotData2D, StoredSkeleton2D, StoredSkin2D,
    StoredSkinEntry2D, VertexVertices2D,
};
use crate::sockets::SocketAttachment2D;
#[cfg(feature = "physics-2d")]
use crate::tracks::{
    ANIMATION_CLIP_2D_FORMAT_VERSION, AnimationClip2D, DeformKey2D, DeformTimeline2D, ScalarCurveSegment2D,
    StoredAnimationClip2D, Timeline2D,
};
use crate::transform_target::TransformAnimationTarget2D;

#[cfg(feature = "physics-2d")]
mod ragdoll;

pub(super) fn loaded_handle<T: Asset>(id: AssetId, value: T) -> Handle<T> {
    let handle = Handle::<T>::new(id);
    assert!(acacia_loader::engine::handle_set_loading(&handle));
    assert!(acacia_loader::engine::handle_set_loaded(&handle, value));
    handle
}

pub(super) fn make_two_bone_skeleton_with_attachments() -> (AssetId, Handle<Skeleton2D>) {
    let bones = vec![
        BoneData2D {
            name: "root".into(),
            parent: None,
            length: 10.0,
            setup: BonePose2D::IDENTITY,
            inherit: BoneInheritMode::Normal,
            skin_required: false,
        },
        BoneData2D {
            name: "hand".into(),
            parent: Some(0),
            length: 8.0,
            setup: BonePose2D::new(
                NodePose2D::new(Vector2::new(10.0, 0.0), 0.0, Vector2::ONE),
                Vector2::ZERO,
            ),
            inherit: BoneInheritMode::Normal,
            skin_required: false,
        },
        BoneData2D {
            name: "finger".into(),
            parent: Some(1),
            length: 4.0,
            setup: BonePose2D::new(
                NodePose2D::new(Vector2::new(5.0, 0.0), 0.0, Vector2::ONE),
                Vector2::ZERO,
            ),
            inherit: BoneInheritMode::Normal,
            skin_required: false,
        },
    ];
    let slots = vec![
        SlotData2D {
            name: "muzzle".into(),
            bone: 1,
            color: Color::WHITE,
            dark_color: None,
            attachment: Some("tip_point".into()),
            blend_mode: SlotBlendMode::Normal,
        },
        SlotData2D {
            name: "hitbox".into(),
            bone: 1,
            color: Color::WHITE,
            dark_color: None,
            attachment: Some("box_a".into()),
            blend_mode: SlotBlendMode::Normal,
        },
    ];
    let entries = vec![
        StoredSkinEntry2D {
            slot: 0,
            name: "tip_point".into(),
            attachment: Attachment2D::Point(PointAttachment2D {
                position: Vector2::new(4.0, 2.0),
                rotation: FRAC_PI_2,
            }),
        },
        StoredSkinEntry2D {
            slot: 1,
            name: "box_a".into(),
            attachment: Attachment2D::BoundingBox(BoundingBoxAttachment2D {
                vertices: VertexVertices2D::Local(vec![
                    Vector2::new(-1.0, -1.0),
                    Vector2::new(1.0, -1.0),
                    Vector2::new(1.0, 1.0),
                    Vector2::new(-1.0, 1.0),
                ]),
            }),
        },
        StoredSkinEntry2D {
            slot: 1,
            name: "box_b".into(),
            attachment: Attachment2D::BoundingBox(BoundingBoxAttachment2D {
                vertices: VertexVertices2D::Local(vec![
                    Vector2::new(0.0, 0.0),
                    Vector2::new(6.0, 0.0),
                    Vector2::new(3.0, 4.0),
                ]),
            }),
        },
    ];
    let stored = StoredSkeleton2D {
        version: SKELETON2D_FORMAT_VERSION,
        name: "rig".into(),
        bones,
        slots,
        default_skin: StoredSkin2D {
            version: SKELETON2D_FORMAT_VERSION,
            name: "default".into(),
            skeleton: AssetId::NIL,
            bones: Vec::new(),
            ik_constraints: Vec::new(),
            transform_constraints: Vec::new(),
            path_constraints: Vec::new(),
            physics_constraints: Vec::new(),
            entries,
        },
        ik_constraints: Vec::new(),
        transform_constraints: Vec::new(),
        path_constraints: Vec::new(),
        physics_constraints: Vec::new(),
        named_skins: Vec::new(),
        named_clips: Vec::new(),
    };
    let id = AssetId::new();
    let skel = Skeleton2D::from_stored(stored).expect("valid 2D skeleton");
    (id, loaded_handle(id, skel))
}

pub(super) fn tick_app(app: &mut App, delta_secs: f32, execution: FrameExecution) {
    {
        let mut time = app.world.resource_mut::<acacia_app::Time>();
        acacia_app::engine::TimeState::of_mut(&mut time).advance_seconds_before_schedule(delta_secs);
    }
    if let Some(mut fixed) = app.world.get_resource_mut::<FixedTimestep>() {
        fixed.delta_secs = delta_secs;
    }
    app.schedule.run_frame(&mut app.world, execution);
}

fn setup_test_app() -> App {
    let mut app = App::new();
    app.add_plugin(AnimationPlugin2D);
    app.add_resource(acacia_app::engine::TimeState::new().into_time());
    app.add_resource(FixedTimestep::with_fixed_delta(0.05));
    app.world.register_component::<Transform2D>("Transform2D");
    app.world.register_component::<Parent>("Parent");
    app
}

#[test]
fn socket_attachment_2d_descriptor_round_trips_and_rejects_non_finite() {
    let mut world = World::new();
    world.register_component::<SocketAttachment2D>("SocketAttachment2D");
    let mut registry = NodeComponentRegistry::new();
    register_socket_attachment_2d_descriptor(&mut registry);

    let source = world.spawn();
    let _source_id = world.assign_id(source);

    let holder = world.spawn();
    let authored = SocketAttachment2D::bone("hand")
        .with_source(Some(source))
        .with_slot_name("muzzle")
        .with_offset_position(Vector2::new(3.5, -1.25))
        .with_offset_rotation(0.75)
        .with_offset_scale(Vector2::new(2.0, 0.5));
    world.add_component(holder, authored.clone());

    let reg = registry.get_by_name(SocketAttachment2D::COMPONENT_NAME).unwrap();
    let encoded = (reg.serialize_fn.as_ref().unwrap())(&world, holder).unwrap().unwrap();
    let loaded = world.spawn();
    (reg.deserialize_fn)(&mut world, loaded, &encoded).unwrap();
    assert_eq!(*world.get_component::<SocketAttachment2D>(loaded).unwrap(), authored);

    let mut bad = Table::new();
    bad.insert("OffsetRotation".into(), Value::Float(f64::NAN));
    let bad_entity = world.spawn();
    assert!((reg.deserialize_fn)(&mut world, bad_entity, &Value::Table(bad)).is_err());

    let mut bad_scale = Table::new();
    bad_scale.insert(
        "OffsetScale".into(),
        Value::Array(vec![Value::Float(1.0), Value::Float(f64::INFINITY)]),
    );
    let bad_entity_2 = world.spawn();
    assert!((reg.deserialize_fn)(&mut world, bad_entity_2, &Value::Table(bad_scale)).is_err());
}

#[test]
fn socket_attachment_2d_tracks_bone_point_slot_chains_and_children_with_n27_guard() {
    let mut app = setup_test_app();
    let (_, skel_handle) = make_two_bone_skeleton_with_attachments();

    let anim_a = app.world.spawn();
    let mut a = Animator2D::new(skel_handle.clone());
    a.set_auto_play(false);
    app.world.add_component(anim_a, a);
    app.world.add_component(
        anim_a,
        Transform2D::identity().with_local_position(Vector2::new(100.0, 50.0)),
    );
    app.world.add_component(
        anim_a,
        acacia_ecs::engine::world_transform_2d(Vec2::new(100.0, 50.0), 0.0, Vec2::ONE),
    );

    let bone_socket = app.world.spawn();
    app.world.add_component(bone_socket, Parent(anim_a));
    app.world.add_component(
        bone_socket,
        SocketAttachment2D::bone("hand").with_offset_position(Vector2::new(2.0, 3.0)),
    );

    let point_socket = app.world.spawn();
    app.world.add_component(
        point_socket,
        SocketAttachment2D::point_slot("muzzle")
            .with_source(Some(anim_a))
            .with_offset_position(Vector2::new(1.0, 0.0)),
    );

    let child_of_socket = app.world.spawn();
    app.world.add_component(child_of_socket, Parent(bone_socket));
    app.world.add_component(
        child_of_socket,
        Transform2D::identity().with_local_position(Vector2::new(0.0, 5.0)),
    );
    app.world.add_component(child_of_socket, WorldTransform2D::identity());

    let anim_b = app.world.spawn();
    let mut b = Animator2D::new(skel_handle);
    b.set_auto_play(false);
    app.world.add_component(anim_b, b);
    app.world
        .add_component(anim_b, SocketAttachment2D::bone("hand").with_source(Some(anim_a)));
    let chained_socket = app.world.spawn();
    app.world.add_component(
        chained_socket,
        SocketAttachment2D::bone("hand").with_source(Some(anim_b)),
    );

    tick_app(&mut app, 0.016, FrameExecution::UpdateOnly);

    assert!(
        app.world
            .resource::<WorldPlacedComponents>()
            .place(&app.world, bone_socket)
    );

    let bone_gt = *app.world.get_component::<WorldTransform2D>(bone_socket).unwrap();
    assert!((bone_gt.position().to_glam() - Vec2::new(112.0, 53.0)).length() < 1e-4);

    let child_gt = *app.world.get_component::<WorldTransform2D>(child_of_socket).unwrap();
    assert!((child_gt.position().to_glam() - Vec2::new(112.0, 58.0)).length() < 1e-4);

    let point_gt = *app.world.get_component::<WorldTransform2D>(point_socket).unwrap();
    assert!((point_gt.position().to_glam() - Vec2::new(114.0, 53.0)).length() < 1e-4);
    assert!((point_gt.rotation() - FRAC_PI_2).abs() < 1e-4);

    let chained_gt = *app.world.get_component::<WorldTransform2D>(chained_socket).unwrap();
    assert!((chained_gt.position().to_glam() - Vec2::new(120.0, 50.0)).length() < 1e-4);

    let mut reader = ChangeReader::from_cursor(app.world.change_cursor());
    tick_app(&mut app, 0.016, FrameExecution::UpdateOnly);
    let mut changed = Vec::new();
    app.world
        .query_each_tracked::<Entity, Active, Changed<WorldTransform2D>>(&mut reader, |e| {
            changed.push(e);
        });
    assert!(
        changed.is_empty(),
        "unchanged socket and child transforms must not be marked changed: {changed:?}"
    );

    app.world.add_component(bone_socket, Transform2D::identity());
    let mut local_reader = ChangeReader::from_cursor(app.world.change_cursor());
    assert!(app.world.remove_component::<SocketAttachment2D>(bone_socket));
    let mut changed_locals = Vec::new();
    app.world
        .query_each_tracked::<Entity, Active, Changed<Transform2D>>(&mut local_reader, |e| {
            changed_locals.push(e);
        });
    assert_eq!(changed_locals, vec![bone_socket]);
}

#[test]
fn transform_animation_target_2d_descriptor_and_nearest_controller_binding() {
    let mut world = World::new();
    world.register_component::<TransformAnimationTarget2D>("TransformAnimationTarget2D");
    let mut registry = NodeComponentRegistry::new();
    register_transform_animation_target_2d_descriptor(&mut registry);

    let desc = TransformAnimationTarget2D::component_descriptor();
    assert_eq!(desc.key.as_str(), "acacia.animation.TransformAnimationTarget2D");
    #[cfg(feature = "authoring")]
    assert!(desc.classification.hidden && desc.classification.serializable);

    let reg = registry
        .get_by_name(TransformAnimationTarget2D::COMPONENT_NAME)
        .unwrap();
    let entity = world.spawn();
    world.add_component(entity, TransformAnimationTarget2D::new(2, 0.5));
    let encoded = (reg.serialize_fn.as_ref().unwrap())(&world, entity).unwrap().unwrap();
    let loaded = world.spawn();
    (reg.deserialize_fn)(&mut world, loaded, &encoded).unwrap();
    assert_eq!(
        *world.get_component::<TransformAnimationTarget2D>(loaded).unwrap(),
        TransformAnimationTarget2D::new(2, 0.5)
    );

    let mut app = setup_test_app();
    let (_, skel_handle) = make_two_bone_skeleton_with_attachments();

    let ctrl_a = app.world.spawn();
    let mut anim_a = Animator2D::new(skel_handle.clone());
    anim_a.set_auto_play(false);
    app.world.add_component(ctrl_a, anim_a);

    let disabled_ctrl = app.world.spawn();
    app.world.add_component(disabled_ctrl, Parent(ctrl_a));
    let mut anim_dis = Animator2D::new(skel_handle);
    anim_dis.set_auto_play(false);
    app.world.add_component(disabled_ctrl, anim_dis);
    app.world.set_component_enabled::<Animator2D>(disabled_ctrl, false);

    let target_a = app.world.spawn();
    app.world.add_component(target_a, Parent(ctrl_a));
    app.world
        .add_component(target_a, TransformAnimationTarget2D::new(1, 2.0));
    app.world.add_component(target_a, Transform2D::identity());

    let target_blocked = app.world.spawn();
    app.world.add_component(target_blocked, Parent(disabled_ctrl));
    app.world
        .add_component(target_blocked, TransformAnimationTarget2D::new(1, 2.0));
    app.world.add_component(target_blocked, Transform2D::identity());

    tick_app(&mut app, 0.016, FrameExecution::UpdateOnly);

    let tf_a = *app.world.get_component::<Transform2D>(target_a).unwrap();
    assert_eq!(tf_a.local_position(), Vector2::new(20.0, 0.0));
    assert_eq!(tf_a.local_scale(), Vector2::new(2.0, 2.0));
    assert_eq!(
        *app.world.get_component::<Transform2D>(target_blocked).unwrap(),
        Transform2D::identity()
    );

    let mut reader = ChangeReader::from_cursor(app.world.change_cursor());
    tick_app(&mut app, 0.016, FrameExecution::UpdateOnly);
    let mut changed = Vec::new();
    app.world
        .query_each_tracked::<Entity, Active, Changed<Transform2D>>(&mut reader, |e| {
            changed.push(e);
        });
    assert!(changed.is_empty(), "unchanged transform target dirtied: {changed:?}");
}

#[test]
fn skeleton_collider_descriptor_round_trips_with_optional_source() {
    let mut world = World::new();
    world.register_component::<SkeletonCollider>("SkeletonCollider");
    let mut registry = NodeComponentRegistry::new();
    register_skeleton_collider_descriptor(&mut registry);

    let src = world.spawn();
    let _src_id = world.assign_id(src);
    let entity = world.spawn();
    let sc = SkeletonCollider::new("hitbox")
        .with_source(Some(src))
        .with_attachment_override("box_b")
        .with_is_trigger(true);
    world.add_component(entity, sc.clone());

    let reg = registry.get_by_name(SkeletonCollider::COMPONENT_NAME).unwrap();
    let encoded = (reg.serialize_fn.as_ref().unwrap())(&world, entity).unwrap().unwrap();
    let loaded = world.spawn();
    (reg.deserialize_fn)(&mut world, loaded, &encoded).unwrap();
    assert_eq!(*world.get_component::<SkeletonCollider>(loaded).unwrap(), sc);
}

#[test]
fn register_all_animation_2d_descriptors_includes_all_eight_components() {
    let mut registry = NodeComponentRegistry::new();
    register_animation_2d_node_descriptors(&mut registry);
    for name in [
        "SpriteAnimator",
        "Animator2D",
        "SkeletonRenderer",
        "SkeletonShadowCaster",
        "SocketAttachment2D",
        "TransformAnimationTarget2D",
        "SkeletonCollider",
        "RagdollMapping2D",
    ] {
        assert!(
            registry.get_by_name(name).is_some(),
            "missing 2D animation descriptor `{name}`"
        );
    }
}

#[cfg(feature = "physics-2d")]
#[test]
fn skeleton_collider_syncs_deformed_polygon_guards_n27_and_toggles_on_missing_attachment() {
    use acacia_ecs::CollisionFilter;
    use acacia_physics2d::{Collider2D, ColliderShape2D};

    let mut app = setup_test_app();
    let (skel_id, skel_handle) = make_two_bone_skeleton_with_attachments();

    let ffd_clip = AnimationClip2D::from_stored(StoredAnimationClip2D {
        version: ANIMATION_CLIP_2D_FORMAT_VERSION,
        name: "deform".into(),
        skeleton: skel_id,
        duration: 1.0,
        timelines: vec![Timeline2D::Deform(DeformTimeline2D {
            slot: 1,
            skin: None,
            attachment: "box_a".into(),
            vertex_count: 4,
            keys: vec![
                DeformKey2D {
                    time: 0.0,
                    offset: 0,
                    deltas: vec![Vec2::new(2.0, 3.0)],
                    curve: ScalarCurveSegment2D::Linear,
                },
                DeformKey2D {
                    time: 1.0,
                    offset: 0,
                    deltas: vec![Vec2::new(2.0, 3.0)],
                    curve: ScalarCurveSegment2D::Linear,
                },
            ],
        })],
        tags: Vec::new(),
        sync_markers: Vec::new(),
    })
    .expect("valid deform clip");
    let clip_handle = loaded_handle(AssetId::new(), ffd_clip);

    let anim_entity = app.world.spawn();
    let mut anim = Animator2D::new(skel_handle);
    anim.set_clip_handle(clip_handle);
    anim.set_loop_mode(LoopMode::Once);
    app.world.add_component(anim_entity, anim);
    app.world.add_component(
        anim_entity,
        acacia_ecs::engine::world_transform_2d(Vec2::ZERO, 0.0, Vec2::ONE),
    );

    let custom_filter = CollisionFilter {
        membership: 0b0010,
        mask: 0b0100,
    };
    app.world
        .add_component(anim_entity, SkeletonCollider::new("hitbox").with_is_trigger(true));
    app.world
        .add_component(anim_entity, Collider2D::default().with_filter(custom_filter));

    tick_app(&mut app, 0.016, FrameExecution::UpdateOnly);

    {
        let col = app.world.get_component::<Collider2D>(anim_entity).unwrap();
        assert!(col.is_trigger());
        assert_eq!(col.filter(), custom_filter);
        let expected = vec![
            Vec2::new(11.0, 2.0),
            Vec2::new(11.0, -1.0),
            Vec2::new(11.0, 1.0),
            Vec2::new(9.0, 1.0),
        ];
        assert_eq!(
            col.shape(),
            &ColliderShape2D::Polygon {
                vertices: expected.to_script()
            }
        );
    }

    let mut col_reader = ChangeReader::from_cursor(app.world.change_cursor());
    tick_app(&mut app, 0.016, FrameExecution::UpdateOnly);
    let mut changed_colliders = Vec::new();
    app.world
        .query_each_tracked::<Entity, Active, Changed<Collider2D>>(&mut col_reader, |e| {
            changed_colliders.push(e);
        });
    assert!(
        changed_colliders.is_empty(),
        "unchanged SkeletonCollider polygon must not mark Collider2D changed: {changed_colliders:?}"
    );

    app.world
        .get_component_mut::<SkeletonCollider>(anim_entity)
        .unwrap()
        .set_attachment_override("box_b");
    tick_app(&mut app, 0.016, FrameExecution::UpdateOnly);
    {
        let col = app.world.get_component::<Collider2D>(anim_entity).unwrap();
        assert_eq!(
            col.shape(),
            &ColliderShape2D::Polygon {
                vertices: vec![
                    Vector2::new(10.0, 0.0),
                    Vector2::new(16.0, 0.0),
                    Vector2::new(13.0, 4.0)
                ],
            }
        );
    }

    app.world
        .get_component_mut::<SkeletonCollider>(anim_entity)
        .unwrap()
        .set_attachment_override("missing");
    tick_app(&mut app, 0.016, FrameExecution::UpdateOnly);
    assert!(
        app.world.query_one::<&Collider2D, Active, ()>(anim_entity).is_none(),
        "Collider2D must be disabled when no BoundingBox attachment is active"
    );

    app.world
        .get_component_mut::<SkeletonCollider>(anim_entity)
        .unwrap()
        .set_attachment_override("box_b");
    tick_app(&mut app, 0.016, FrameExecution::UpdateOnly);
    let col = app
        .world
        .query_one::<&Collider2D, Active, ()>(anim_entity)
        .expect("Collider2D re-enabled");
    assert_eq!(col.get().filter(), custom_filter);
}

#[cfg(feature = "physics-2d")]
#[test]
fn skeleton_collider_reenables_after_component_disabled_and_enabled_while_off() {
    use acacia_physics2d::Collider2D;

    let mut app = setup_test_app();
    let (_, skel_handle) = make_two_bone_skeleton_with_attachments();

    let entity = app.world.spawn();
    app.world.add_component(entity, Animator2D::new(skel_handle));
    app.world.add_component(
        entity,
        acacia_ecs::engine::world_transform_2d(Vec2::ZERO, 0.0, Vec2::ONE),
    );
    app.world.add_component(entity, SkeletonCollider::new("hitbox"));
    app.world.add_component(entity, Collider2D::default());

    tick_app(&mut app, 0.016, FrameExecution::UpdateOnly);
    assert!(app.world.query_one::<&Collider2D, Active, ()>(entity).is_some());

    app.world
        .get_component_mut::<SkeletonCollider>(entity)
        .unwrap()
        .set_attachment_override("missing");
    tick_app(&mut app, 0.016, FrameExecution::UpdateOnly);
    assert!(app.world.query_one::<&Collider2D, Active, ()>(entity).is_none());

    // Disabling SkeletonCollider while Collider2D is off relinquishes ownership
    // without resurrecting a stale or default collider shape.
    app.world.set_component_enabled::<SkeletonCollider>(entity, false);
    tick_app(&mut app, 0.016, FrameExecution::UpdateOnly);
    assert!(app.world.query_one::<&Collider2D, Active, ()>(entity).is_none());

    // Re-enabling SkeletonCollider with a valid shape must turn Collider2D back on.
    app.world.set_component_enabled::<SkeletonCollider>(entity, true);
    app.world
        .get_component_mut::<SkeletonCollider>(entity)
        .unwrap()
        .set_attachment_override("box_b");
    tick_app(&mut app, 0.016, FrameExecution::UpdateOnly);
    assert!(
        app.world.query_one::<&Collider2D, Active, ()>(entity).is_some(),
        "Collider2D must re-enable after SkeletonCollider is toggled off and back on with a polygon"
    );

    // Removing SkeletonCollider while Collider2D is off also leaves Collider2D off.
    app.world
        .get_component_mut::<SkeletonCollider>(entity)
        .unwrap()
        .set_attachment_override("missing");
    tick_app(&mut app, 0.016, FrameExecution::UpdateOnly);
    assert!(app.world.query_one::<&Collider2D, Active, ()>(entity).is_none());
    app.world.remove_component::<SkeletonCollider>(entity);
    tick_app(&mut app, 0.016, FrameExecution::UpdateOnly);
    assert!(
        app.world.query_one::<&Collider2D, Active, ()>(entity).is_none(),
        "removing SkeletonCollider while off must not resurrect a stale Collider2D"
    );
}

#[cfg(feature = "physics-2d")]
#[test]
fn skeleton_collider_reenables_after_node_deactivated_and_reactivated_while_off() {
    use acacia_physics2d::Collider2D;

    let mut app = setup_test_app();
    let (_, skel_handle) = make_two_bone_skeleton_with_attachments();

    let entity = app.world.spawn();
    app.world.add_component(entity, Animator2D::new(skel_handle));
    app.world.add_component(
        entity,
        acacia_ecs::engine::world_transform_2d(Vec2::ZERO, 0.0, Vec2::ONE),
    );
    app.world.add_component(entity, SkeletonCollider::new("hitbox"));
    app.world.add_component(entity, Collider2D::default());

    tick_app(&mut app, 0.016, FrameExecution::UpdateOnly);
    assert!(app.world.query_one::<&Collider2D, Active, ()>(entity).is_some());

    app.world
        .get_component_mut::<SkeletonCollider>(entity)
        .unwrap()
        .set_attachment_override("missing");
    tick_app(&mut app, 0.016, FrameExecution::UpdateOnly);
    assert!(app.world.query_one::<&Collider2D, Active, ()>(entity).is_none());

    app.world.set_active(entity, false);
    tick_app(&mut app, 0.016, FrameExecution::UpdateOnly);

    app.world.set_active(entity, true);
    app.world
        .get_component_mut::<SkeletonCollider>(entity)
        .unwrap()
        .set_attachment_override("box_b");
    tick_app(&mut app, 0.016, FrameExecution::UpdateOnly);
    assert!(
        app.world.query_one::<&Collider2D, Active, ()>(entity).is_some(),
        "pooled node reactivated with a bounding box must re-enable Collider2D"
    );
}

#[cfg(feature = "physics-2d")]
#[test]
fn skeleton_collider_clone_created_while_source_collider_is_off_enables_with_polygon() {
    use acacia_physics2d::{Collider2D, ColliderShape2D};

    let mut app = setup_test_app();
    let (_, skel_handle) = make_two_bone_skeleton_with_attachments();

    let source = app.world.spawn();
    app.world.add_component(source, Animator2D::new(skel_handle));
    app.world.add_component(
        source,
        acacia_ecs::engine::world_transform_2d(Vec2::ZERO, 0.0, Vec2::ONE),
    );
    app.world.add_component(
        source,
        SkeletonCollider::new("hitbox").with_attachment_override("missing"),
    );
    app.world.add_component(source, Collider2D::default());

    tick_app(&mut app, 0.016, FrameExecution::UpdateOnly);
    assert!(app.world.query_one::<&Collider2D, Active, ()>(source).is_none());

    let cloned = app.world.clone_entity_recursive(source, None).expect("cloned entity");
    assert!(app.world.query_one::<&Collider2D, Active, ()>(cloned).is_none());

    app.world
        .get_component_mut::<SkeletonCollider>(cloned)
        .unwrap()
        .set_attachment_override("box_b");
    tick_app(&mut app, 0.016, FrameExecution::UpdateOnly);

    let cloned_col = app
        .world
        .query_one::<&Collider2D, Active, ()>(cloned)
        .expect("cloned Collider2D must enable once its SkeletonCollider resolves a polygon");
    assert_eq!(
        cloned_col.get().shape(),
        &ColliderShape2D::Polygon {
            vertices: vec![
                Vector2::new(10.0, 0.0),
                Vector2::new(16.0, 0.0),
                Vector2::new(13.0, 4.0)
            ],
        }
    );
    assert!(app.world.query_one::<&Collider2D, Active, ()>(source).is_none());
}

#[test]
fn prerender_pins_2d_targets_and_sockets_between_propagate_transforms_and_2d_consumers() {
    use std::sync::{Arc, Mutex};

    let order: Arc<Mutex<Vec<&'static str>>> = Arc::new(Mutex::new(Vec::new()));
    let record = |label: &'static str| {
        let log = Arc::clone(&order);
        move |_world: &mut acacia_ecs::World| {
            log.lock().unwrap().push(label);
        }
    };

    let mut app = App::new();
    // Register 2D consumers BEFORE AnimationPlugin2D and PropagateTransforms AFTER it,
    // proving explicit set edges govern PreRender regardless of plugin install order.
    app.add_exclusive_system_to_set(
        acacia_ecs::Phase::PreRender,
        "PrepareShadow2DFrame",
        record("PrepareShadow2DFrame"),
    );
    app.add_exclusive_system_to_set(acacia_ecs::Phase::PreRender, "CollectGizmos", record("CollectGizmos"));
    app.add_plugin(AnimationPlugin2D);
    app.add_exclusive_system_to_set(
        acacia_ecs::Phase::PreRender,
        crate::sockets::SOCKET_CHILD_TRANSFORMS_2D_SET,
        record("SocketChildTransforms2D"),
    );
    app.add_exclusive_system_to_set(
        acacia_ecs::Phase::PreRender,
        crate::transform_target::TRANSFORM_ANIMATION_TARGET_SOURCES_2D_SET,
        record("TransformAnimationTargetSources2D"),
    );
    app.add_exclusive_system_to_set(
        acacia_ecs::Phase::PreRender,
        "PropagateTransforms",
        record("PropagateTransforms"),
    );

    app.run_frame(FrameExecution::UpdateAndRender);

    let trace = order.lock().unwrap().clone();
    let idx = |label: &str| trace.iter().position(|&item| item == label).unwrap();
    assert!(
        idx("PropagateTransforms") < idx("TransformAnimationTargetSources2D"),
        "expected PropagateTransforms before TransformAnimationTargetSources2D, got {trace:?}"
    );
    assert!(
        idx("TransformAnimationTargetSources2D") < idx("SocketChildTransforms2D"),
        "expected TransformAnimationTargetSources2D before SocketChildTransforms2D, got {trace:?}"
    );
    assert!(
        idx("SocketChildTransforms2D") < idx("PrepareShadow2DFrame"),
        "expected SocketChildTransforms2D before PrepareShadow2DFrame, got {trace:?}"
    );
    assert!(
        idx("SocketChildTransforms2D") < idx("CollectGizmos"),
        "expected SocketChildTransforms2D before CollectGizmos, got {trace:?}"
    );
}
