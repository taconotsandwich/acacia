use super::*;

#[test]
fn montage_reimport_with_more_sections_crosses_into_added_section_without_stale_copy() {
    let mut app = App::new();
    app.add_resource(AssetServer::new());
    app.add_plugin(AnimationPlugin2D);
    app.add_resource(Time::default());

    let skel_id = id(700);
    let base_clip_id = id(701);
    let intro_clip_id = id(702);
    let added_clip_id = id(703);
    let graph_id = id(704);
    let montage_id = id(705);

    let skel_bytes = crate::skeleton::encode_skeleton_2d(&stored_two_bone_skeleton()).unwrap();
    let base_clip = clip_translate("base", 1.0, (0.0, 0.0), None, Vec::new());
    let intro_clip = clip_translate("intro", 0.4, (10.0, 10.0), None, Vec::new());
    let added_clip = clip_translate("added", 0.4, (77.0, 77.0), None, Vec::new());

    let v1_montage = Montage2DDescriptor {
        slot: "upper".into(),
        blend_in: BlendParams2D::default(),
        blend_out: BlendParams2D::default(),
        blend_out_trigger: 0.0,
        interruption: MontageInterruption2D::default(),
        sections: vec![Montage2DSectionDescriptor {
            name: "intro".into(),
            clip: intro_clip_id,
            clip_start: 0.0,
            clip_end: 0.2,
            next_section: None,
            speed: 1.0,
            events: Vec::new(),
        }],
    }
    .compile(|_| Some(0.4))
    .unwrap();
    let (skel_handle, montage_handle) = {
        let mut server = app.world.resource_mut::<AssetServer>();
        let skel_h = server.load_from_bytes::<Skeleton2D>(skel_id, &skel_bytes);
        register_clip(&mut server, base_clip_id, &base_clip);
        register_clip(&mut server, intro_clip_id, &intro_clip);
        register_clip(&mut server, added_clip_id, &added_clip);
        let montage_h = register_montage(&mut server, montage_id, &v1_montage);
        (skel_h, montage_h)
    };

    let graph_asset = compile_descriptor_2d(&AnimationGraph2DDescriptor {
        skeleton_id: skel_id,
        parameters: Vec::new(),
        slots: vec![AnimationSlotDescriptor {
            id: AnimationSlotId(1),
            name: "upper".into(),
        }],
        nodes: vec![
            AnimationNode2DDescriptor::Clip {
                id: AnimationNodeId(1),
                clip_id: base_clip_id,
                loop_mode: LoopMode::Loop,
                speed: 1.0,
                speed_parameter: None,
            },
            AnimationNode2DDescriptor::MontageSlot {
                id: AnimationNodeId(2),
                slot: AnimationSlotId(1),
                source: AnimationNodeId(1),
                mask: None,
            },
        ],
        output: AnimationNodeId(2),
        source_nodes: Vec::new(),
    })
    .unwrap();

    let entity = app.world.spawn();
    let mut animator = Animator2D::new(skel_handle);
    animator.set_graph_handle(Handle::from_loaded(graph_id, Arc::new(graph_asset)));
    app.world.add_component(entity, animator);

    {
        let mut anim = app.world.get_component_mut::<Animator2D>(entity).unwrap();
        let loaded = montage_handle.get().unwrap();
        anim.play_loaded_montage(&loaded, montage_id, MontagePlayOptions2D::new(SlotReplacement::Cut));
    }
    tick_update(&mut app, 0.1);

    let v2_montage = Montage2DDescriptor {
        slot: "upper".into(),
        blend_in: BlendParams2D::default(),
        blend_out: BlendParams2D::default(),
        blend_out_trigger: 0.0,
        interruption: MontageInterruption2D::default(),
        sections: vec![
            Montage2DSectionDescriptor {
                name: "intro".into(),
                clip: intro_clip_id,
                clip_start: 0.0,
                clip_end: 0.2,
                next_section: Some("added".into()),
                speed: 1.0,
                events: Vec::new(),
            },
            Montage2DSectionDescriptor {
                name: "added".into(),
                clip: added_clip_id,
                clip_start: 0.0,
                clip_end: 0.3,
                next_section: None,
                speed: 1.0,
                events: Vec::new(),
            },
        ],
    }
    .compile(|_| Some(0.4))
    .unwrap();
    let v2_bytes = encode_montage_2d(&v2_montage).unwrap();
    {
        let server = app.world.resource::<AssetServer>();
        server
            .perform_reload(montage_id, &v2_bytes)
            .expect("reload montage with 2 sections");
        server.process_dependencies();
    }

    let h2 = {
        let mut anim = app.world.get_component_mut::<Animator2D>(entity).unwrap();
        let loaded = montage_handle.get().unwrap();
        assert_eq!(loaded.sections().len(), 2);
        anim.play_loaded_montage(&loaded, montage_id, MontagePlayOptions2D::new(SlotReplacement::Cut))
    };
    tick_update(&mut app, 0.25);

    let anim = app.world.get_component::<Animator2D>(entity).unwrap();
    assert_eq!(anim.query_playback(h2).result, PlaybackResult::Active);
    let root_x = anim.pose().bone_local_pose(0).unwrap().trs.position.x;
    assert!(
        (root_x - 77.0).abs() < 1e-4,
        "expected added section pose x=77.0 after crossing section link, got {root_x}"
    );
}

#[test]
fn montage_reimport_with_fewer_sections_terminates_stale_link_as_target_lost() {
    let mut app = App::new();
    app.add_resource(AssetServer::new());
    app.add_plugin(AnimationPlugin2D);
    app.add_resource(Time::default());

    let skel_id = id(710);
    let clip_id = id(711);
    let graph_id = id(712);
    let montage_id = id(713);

    let skel_bytes = crate::skeleton::encode_skeleton_2d(&stored_two_bone_skeleton()).unwrap();
    let clip = clip_translate("c", 0.5, (15.0, 15.0), None, Vec::new());

    let two_sections = Montage2DDescriptor {
        slot: "upper".into(),
        blend_in: BlendParams2D::default(),
        blend_out: BlendParams2D::default(),
        blend_out_trigger: 0.0,
        interruption: MontageInterruption2D::default(),
        sections: vec![
            Montage2DSectionDescriptor {
                name: "s0".into(),
                clip: clip_id,
                clip_start: 0.0,
                clip_end: 0.2,
                next_section: Some("s1".into()),
                speed: 1.0,
                events: Vec::new(),
            },
            Montage2DSectionDescriptor {
                name: "s1".into(),
                clip: clip_id,
                clip_start: 0.2,
                clip_end: 0.4,
                next_section: None,
                speed: 1.0,
                events: Vec::new(),
            },
        ],
    }
    .compile(|_| Some(0.5))
    .unwrap();
    let (skel_handle, montage_handle) = {
        let mut server = app.world.resource_mut::<AssetServer>();
        let skel_h = server.load_from_bytes::<Skeleton2D>(skel_id, &skel_bytes);
        register_clip(&mut server, clip_id, &clip);
        let montage_h = register_montage(&mut server, montage_id, &two_sections);
        (skel_h, montage_h)
    };

    let graph_asset = compile_descriptor_2d(&AnimationGraph2DDescriptor {
        skeleton_id: skel_id,
        parameters: Vec::new(),
        slots: vec![AnimationSlotDescriptor {
            id: AnimationSlotId(1),
            name: "upper".into(),
        }],
        nodes: vec![
            AnimationNode2DDescriptor::Clip {
                id: AnimationNodeId(1),
                clip_id,
                loop_mode: LoopMode::Loop,
                speed: 1.0,
                speed_parameter: None,
            },
            AnimationNode2DDescriptor::MontageSlot {
                id: AnimationNodeId(2),
                slot: AnimationSlotId(1),
                source: AnimationNodeId(1),
                mask: None,
            },
        ],
        output: AnimationNodeId(2),
        source_nodes: Vec::new(),
    })
    .unwrap();

    let entity = app.world.spawn();
    let mut animator = Animator2D::new(skel_handle);
    animator.set_graph_handle(Handle::from_loaded(graph_id, Arc::new(graph_asset)));
    app.world.add_component(entity, animator);

    let handle = {
        let mut anim = app.world.get_component_mut::<Animator2D>(entity).unwrap();
        let loaded = montage_handle.get().unwrap();
        anim.play_loaded_montage(&loaded, montage_id, MontagePlayOptions2D::new(SlotReplacement::Cut))
    };
    tick_update(&mut app, 0.1);

    let one_section = Montage2DDescriptor {
        slot: "upper".into(),
        blend_in: BlendParams2D::default(),
        blend_out: BlendParams2D::default(),
        blend_out_trigger: 0.0,
        interruption: MontageInterruption2D::default(),
        sections: vec![Montage2DSectionDescriptor {
            name: "s0".into(),
            clip: clip_id,
            clip_start: 0.0,
            clip_end: 0.2,
            next_section: None,
            speed: 1.0,
            events: Vec::new(),
        }],
    }
    .compile(|_| Some(0.5))
    .unwrap();
    let one_bytes = encode_montage_2d(&one_section).unwrap();
    {
        let server = app.world.resource::<AssetServer>();
        server
            .perform_reload(montage_id, &one_bytes)
            .expect("reload montage with 1 section");
        server.process_dependencies();
    }

    tick_update(&mut app, 0.15);

    let anim = app.world.get_component::<Animator2D>(entity).unwrap();
    let status = anim.query_playback(handle);
    assert_eq!(status.result, PlaybackResult::TargetLost);
    assert_eq!(status.contribution, PlaybackContribution::None);
}

#[test]
fn synced_follower_cursor_terminates_without_looping_for_sub_ulp_duration() {
    use crate::graph::eval::synced_follower_cursor;

    let leader = clip_translate("leader", 1.0, (0.0, 1.0), None, Vec::new());
    let follower = clip_translate("follower", 0.0005, (0.0, 1.0), None, Vec::new());
    let sync = SyncGroupConfig {
        group_name: "locomotion".into(),
        marker_based: false,
    };

    for (prev, leader_time) in [
        (20_000.0_f32, 0.5_f32),
        (f32::from_bits(20_000.0_f32.to_bits() + 44), 0.0_f32),
    ] {
        let cursor = synced_follower_cursor(prev, leader_time, &leader, &follower, &sync);
        assert!(cursor.is_finite(), "cursor must be finite, got {cursor}");
        assert!(
            cursor + f32::EPSILON >= prev,
            "cursor must not move backward below {prev}, got {cursor}"
        );
    }

    let zero_follower = AnimationClip2D::from_stored(StoredAnimationClip2D {
        version: ANIMATION_CLIP_2D_FORMAT_VERSION,
        name: "zero".into(),
        skeleton: AssetId::NIL,
        duration: 0.0,
        timelines: Vec::new(),
        tags: Vec::new(),
        sync_markers: Vec::new(),
    })
    .unwrap();
    let zero_cursor = synced_follower_cursor(20_000.0, 0.5, &leader, &zero_follower, &sync);
    assert_eq!(zero_cursor, 0.0);
}

fn constraint_reload_base_skeleton() -> StoredSkeleton2D {
    use crate::skeleton::{Attachment2D, PathAttachment2D, StoredSkinEntry2D, VertexVertices2D};

    let mut stored = stored_two_bone_skeleton();
    stored.bones[1].length = 10.0;
    stored.bones.push(BoneData2D {
        name: "target".into(),
        parent: Some(0),
        length: 1.0,
        setup: BonePose2D::new(
            NodePose2D::new(Vec2::new(0.0, 10.0), core::f32::consts::FRAC_PI_2, Vec2::ONE),
            Vec2::ZERO,
        ),
        inherit: BoneInheritMode::Normal,
        skin_required: false,
    });
    stored.slots[0].attachment = Some("guide".into());
    stored.default_skin.entries.push(StoredSkinEntry2D {
        slot: 0,
        name: "guide".into(),
        attachment: Attachment2D::Path(PathAttachment2D {
            vertices: VertexVertices2D::Local(vec![
                Vec2::new(0.0, 0.0),
                Vec2::new(0.0, 0.0),
                Vec2::new(10.0, 0.0),
                Vec2::new(20.0, 0.0),
                Vec2::new(30.0, 0.0),
                Vec2::new(30.0, 0.0),
            ]),
            lengths: vec![30.0],
            closed: false,
            constant_speed: true,
        }),
    });
    stored
}

fn setup_graph_animator_for_skeleton_reload(base: &StoredSkeleton2D) -> (App, acacia_ecs::Entity, AssetId) {
    let mut app = App::new();
    app.add_resource(AssetServer::new());
    app.add_plugin(AnimationPlugin2D);
    app.add_resource(Time::default());

    let skel_id = id(750);
    let clip_a_id = id(751);
    let clip_b_id = id(752);
    let graph_id = id(753);

    let skel_bytes = crate::skeleton::encode_skeleton_2d(base).unwrap();
    let clip_a = clip_translate("idle_a", 1.0, (0.0, 0.0), None, Vec::new());
    let clip_b = clip_translate("idle_b", 1.0, (0.0, 0.0), None, Vec::new());

    let skel_handle = {
        let mut server = app.world.resource_mut::<AssetServer>();
        let skel_h = server.load_from_bytes::<Skeleton2D>(skel_id, &skel_bytes);
        register_clip(&mut server, clip_a_id, &clip_a);
        register_clip(&mut server, clip_b_id, &clip_b);
        skel_h
    };

    let graph_asset = compile_descriptor_2d(&AnimationGraph2DDescriptor {
        skeleton_id: skel_id,
        parameters: Vec::new(),
        slots: Vec::new(),
        nodes: vec![
            AnimationNode2DDescriptor::Clip {
                id: AnimationNodeId(1),
                clip_id: clip_a_id,
                loop_mode: LoopMode::Loop,
                speed: 1.0,
                speed_parameter: None,
            },
            AnimationNode2DDescriptor::Clip {
                id: AnimationNodeId(2),
                clip_id: clip_b_id,
                loop_mode: LoopMode::Loop,
                speed: 1.0,
                speed_parameter: None,
            },
            AnimationNode2DDescriptor::Blend2 {
                id: AnimationNodeId(3),
                a: AnimationNodeId(1),
                b: AnimationNodeId(2),
                alpha: 0.5,
                alpha_parameter: None,
                mask: None,
            },
        ],
        output: AnimationNodeId(3),
        source_nodes: Vec::new(),
    })
    .unwrap();

    let entity = app.world.spawn();
    let mut animator = Animator2D::new(skel_handle);
    animator.set_graph_handle(Handle::from_loaded(graph_id, Arc::new(graph_asset)));
    app.world.add_component(entity, animator);

    tick_update(&mut app, 0.05);
    (app, entity, skel_id)
}

#[test]
fn skeleton_reimport_adding_ik_constraint_acts_on_next_graph_frame() {
    use crate::skeleton::IKConstraintData2D;

    let base = constraint_reload_base_skeleton();
    let (mut app, entity, skel_id) = setup_graph_animator_for_skeleton_reload(&base);
    {
        let anim = app.world.get_component::<Animator2D>(entity).unwrap();
        let before = anim.pose().bone_world_affine(1).unwrap();
        assert!(before.matrix2.x_axis.y.abs() < 1e-4);
    }

    let mut updated = base;
    updated.ik_constraints.push(IKConstraintData2D {
        name: "aim_ik".into(),
        order: 0,
        skin_required: false,
        bones: vec![1],
        target: 2,
        bend_direction: 1,
        compress: false,
        stretch: false,
        uniform: false,
        softness: 0.0,
        mix: 1.0,
    });
    let updated_bytes = crate::skeleton::encode_skeleton_2d(&updated).unwrap();
    {
        let server = app.world.resource::<AssetServer>();
        server.perform_reload(skel_id, &updated_bytes).unwrap();
        server.process_dependencies();
    }

    tick_update(&mut app, 0.05);
    let anim = app.world.get_component::<Animator2D>(entity).unwrap();
    assert!(
        anim.pose().is_ik_active(0),
        "re-imported IK constraint must be active on the next graph frame"
    );
    let after = anim.pose().bone_world_affine(1).unwrap();
    assert!(
        after.matrix2.x_axis.y > 0.99,
        "expected IK constraint to rotate bone 1 toward +Y target (0, 10), got {:?}",
        after.matrix2.x_axis
    );
}

#[test]
fn skeleton_reimport_adding_transform_constraint_acts_on_next_graph_frame() {
    use crate::skeleton::TransformConstraintData2D;

    let base = constraint_reload_base_skeleton();
    let (mut app, entity, skel_id) = setup_graph_animator_for_skeleton_reload(&base);

    let mut updated = base;
    updated.transform_constraints.push(TransformConstraintData2D {
        name: "snap_to_target".into(),
        order: 0,
        skin_required: false,
        bones: vec![1],
        target: 2,
        offset: BonePose2D::IDENTITY,
        local: false,
        relative: false,
        mix_rotate: 1.0,
        mix_x: 1.0,
        mix_y: 1.0,
        mix_scale_x: 0.0,
        mix_scale_y: 0.0,
        mix_shear_y: 0.0,
    });
    let updated_bytes = crate::skeleton::encode_skeleton_2d(&updated).unwrap();
    {
        let server = app.world.resource::<AssetServer>();
        server.perform_reload(skel_id, &updated_bytes).unwrap();
        server.process_dependencies();
    }

    tick_update(&mut app, 0.05);
    let anim = app.world.get_component::<Animator2D>(entity).unwrap();
    assert!(
        anim.pose().is_transform_active(0),
        "re-imported transform constraint must be active on the next graph frame"
    );
    let after = anim.pose().bone_world_affine(1).unwrap();
    assert!(
        (after.translation.y - 10.0).abs() < 1e-3,
        "expected transform constraint to place bone 1 at y=10.0, got {:?}",
        after.translation
    );
}

#[test]
fn skeleton_reimport_adding_path_constraint_acts_on_next_graph_frame() {
    use crate::skeleton::{PathConstraintData2D, PathPositionMode, PathRotateMode, PathSpacingMode};

    let base = constraint_reload_base_skeleton();
    let (mut app, entity, skel_id) = setup_graph_animator_for_skeleton_reload(&base);

    let mut updated = base;
    updated.path_constraints.push(PathConstraintData2D {
        name: "follow_guide".into(),
        order: 0,
        skin_required: false,
        bones: vec![1],
        target_slot: 0,
        position_mode: PathPositionMode::Percent,
        spacing_mode: PathSpacingMode::Length,
        rotate_mode: PathRotateMode::Tangent,
        offset_rotation: 0.0,
        position: 0.5,
        spacing: 0.0,
        mix_rotate: 1.0,
        mix_x: 1.0,
        mix_y: 1.0,
    });
    let updated_bytes = crate::skeleton::encode_skeleton_2d(&updated).unwrap();
    {
        let server = app.world.resource::<AssetServer>();
        server.perform_reload(skel_id, &updated_bytes).unwrap();
        server.process_dependencies();
    }

    tick_update(&mut app, 0.05);
    let anim = app.world.get_component::<Animator2D>(entity).unwrap();
    assert!(
        anim.pose().is_path_active(0),
        "re-imported path constraint must be active on the next graph frame"
    );
    let after = anim.pose().bone_world_affine(1).unwrap();
    assert!(
        (after.translation.x - 15.0).abs() < 0.5,
        "expected path constraint at 50% of 30u path to place bone 1 near x=15.0, got {:?}",
        after.translation
    );
}

#[test]
fn skeleton_reimport_adding_physics_constraint_acts_on_next_graph_frame() {
    use crate::skeleton::PhysicsConstraintData2D;

    let base = constraint_reload_base_skeleton();
    let (mut app, entity, skel_id) = setup_graph_animator_for_skeleton_reload(&base);

    let mut updated = base;
    updated.physics_constraints.push(PhysicsConstraintData2D {
        name: "wind_sway".into(),
        order: 0,
        skin_required: false,
        bone: 1,
        inertia: 1.0,
        strength: 10.0,
        damping: 0.85,
        mass_inverse: 1.0,
        wind: 400.0,
        gravity: -300.0,
        mix: 1.0,
        limit: 5000.0,
        x: 1.0,
        y: 1.0,
        rotate: 1.0,
        scale_x: 0.0,
        shear_x: 0.0,
        tx_global: true,
        ty_global: true,
        rotate_global: false,
        scale_x_global: false,
        shear_x_global: false,
        wind_global: true,
        gravity_global: true,
        mix_global: false,
    });
    let updated_bytes = crate::skeleton::encode_skeleton_2d(&updated).unwrap();
    {
        let server = app.world.resource::<AssetServer>();
        server.perform_reload(skel_id, &updated_bytes).unwrap();
        server.process_dependencies();
    }

    tick_update(&mut app, 0.05);
    let anim = app.world.get_component::<Animator2D>(entity).unwrap();
    assert!(
        anim.pose().is_physics_active(0),
        "re-imported physics constraint must be active on the next graph frame"
    );
    let after = anim.pose().bone_world_affine(1).unwrap();
    assert!(
        after.translation.length() > 1e-2,
        "expected physics wind/gravity to displace bone 1 on the next graph frame, got {:?}",
        after.translation
    );
}
