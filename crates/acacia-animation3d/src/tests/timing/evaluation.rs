use super::*;
use crate::graph::descriptor::AnimationGraphDescriptor;
use crate::graph::descriptor::AnimationNodeDescriptor;
use crate::graph::descriptor::encode_animation_graph_descriptor;
use crate::montage::BlendParams;
use crate::montage::Montage3D;
use crate::montage::MontagePlayOptions;
use crate::montage::MontageSection3D;
use acacia_animation_core::AnimationNodeId;
use acacia_animation_core::SlotReplacement;
use acacia_core::playback::PlaybackResult;
use acacia_curve::Ease;
use acacia_ecs::hierarchy::Parent;
use acacia_loader::MemoryProvider;

fn simple_clip_descriptor(skeleton_id: AssetId, clip_id: AssetId) -> AnimationGraphDescriptor {
    AnimationGraphDescriptor {
        source_nodes: Vec::new(),
        skeleton_id,
        parameters: Vec::new(),
        slots: Vec::new(),
        nodes: vec![AnimationNodeDescriptor::Clip {
            id: AnimationNodeId(1),
            clip: clip_id.into(),
            speed_parameter: None,
        }],
        output: AnimationNodeId(1),
    }
}

fn compile_clip_graph(skeleton_id: AssetId, clip_id: AssetId) -> AnimationGraph3D {
    crate::graph::descriptor::compile_descriptor(&simple_clip_descriptor(skeleton_id, clip_id)).expect("compile graph")
}

#[test]
fn skinning_matrices_update_on_first_eval_and_after_external_clear_when_pose_matches() {
    let (mut app, entity) = scene(AnimationUpdateMode::Frame);
    app.world.get_component_mut::<SkinningData>(entity).unwrap().matrices = vec![Mat4::ZERO];

    tick(&mut app, 0.0, FrameExecution::UpdateOnly);
    assert_eq!(
        app.world.get::<SkinningData>(entity).unwrap().matrices,
        vec![Mat4::IDENTITY]
    );

    app.world
        .get_component_mut::<SkinningData>(entity)
        .unwrap()
        .matrices
        .clear();
    tick(&mut app, 0.0, FrameExecution::UpdateOnly);
    assert_eq!(
        app.world.get::<SkinningData>(entity).unwrap().matrices,
        vec![Mat4::IDENTITY]
    );
}

#[test]
fn mismatched_skeleton_writes_rest_pose_once_and_requests_only_the_reset_frame() {
    let ids = SceneIds::new();
    let (mut app, entity) = scene_with(AnimationUpdateMode::Frame, ids);
    {
        let demand = app.world.resource::<FrameDemand>();
        demand.set_update_mode(acacia_app::FrameUpdateMode::OnDemand);
        demand.set_render_mode(acacia_app::FrameRenderMode::OnDemand);
        demand.take_work();
    }

    tick(&mut app, 0.25, FrameExecution::UpdateAndRender);
    close(
        app.world.get::<PoseOutput>(entity).unwrap().local_transforms[0]
            .translation
            .x,
        0.25,
    );
    assert!(app.world.resource::<FrameDemand>().take_work().update);

    let graph_handle = app
        .world
        .get::<Animator3D>(entity)
        .unwrap()
        .graph_instance
        .graph
        .clone();
    let mut mismatched = graph_handle.get().unwrap().as_ref().clone();
    mismatched.skeleton_id = AssetId::new();
    assert!(acacia_loader::engine::handle_reload_with(&graph_handle, mismatched));

    tick(&mut app, 0.25, FrameExecution::UpdateAndRender);
    assert_eq!(
        app.world.get::<PoseOutput>(entity).unwrap().local_transforms,
        app.world
            .get::<SkeletonRef>(entity)
            .unwrap()
            .skeleton
            .get()
            .unwrap()
            .rest_pose
    );
    close(cursor(&app, entity), 0.0);
    assert!(app.world.resource::<FrameDemand>().take_work().update);

    tick(&mut app, 0.25, FrameExecution::UpdateAndRender);
    assert!(!app.world.resource::<FrameDemand>().take_work().update);

    let nil_graph = compile_clip_graph(AssetId::NIL, ids.clip);
    app.world
        .get_component_mut::<Animator3D>(entity)
        .unwrap()
        .set_graph_handle(loaded(nil_graph));
    tick(&mut app, 0.25, FrameExecution::UpdateOnly);
    close(
        app.world.get::<PoseOutput>(entity).unwrap().local_transforms[0]
            .translation
            .x,
        0.25,
    );

    let skeleton = app
        .world
        .get::<SkeletonRef>(entity)
        .unwrap()
        .skeleton
        .get()
        .unwrap()
        .as_ref()
        .clone();
    app.world.get_component_mut::<SkeletonRef>(entity).unwrap().skeleton = loaded_as(AssetId::NIL, skeleton);
    let authored_graph = compile_clip_graph(AssetId::new(), ids.clip);
    app.world
        .get_component_mut::<Animator3D>(entity)
        .unwrap()
        .set_graph_handle(loaded(authored_graph));
    tick(&mut app, 0.25, FrameExecution::UpdateOnly);
    close(
        app.world.get::<PoseOutput>(entity).unwrap().local_transforms[0]
            .translation
            .x,
        0.25,
    );
}

#[test]
fn graph_asset_resolution_adopts_loaded_autoloads_catalog_and_skips_uncatalogued() {
    let ids = SceneIds::new();
    let (mut app, adopted_entity) = scene_with(AnimationUpdateMode::Frame, ids);

    let adopted_graph_id = AssetId::new();
    let adopted_bytes = encode_animation_graph_descriptor(&simple_clip_descriptor(ids.skeleton, ids.clip));
    let adopted_handle = {
        let server = app.world.resource_mut::<AssetServer>();
        let handle = server.load_from_bytes::<AnimationGraph3D>(adopted_graph_id, &adopted_bytes);
        server.process_dependencies();
        handle
    };
    assert_eq!(adopted_handle.state(), AssetState::Loaded);
    app.world
        .get_component_mut::<Animator3D>(adopted_entity)
        .unwrap()
        .set_graph_handle(Handle::new(adopted_graph_id));

    let autoload_graph_id = AssetId::new();
    let autoload_bytes = encode_animation_graph_descriptor(&simple_clip_descriptor(ids.skeleton, ids.clip));
    {
        let mut server = app.world.resource_mut::<AssetServer>();
        crate::test_assets::add_asset_catalog(
            &mut server,
            &[(
                "project://assets/graphs/autoload.acaciadata",
                autoload_graph_id,
                AnimationGraph3D::TYPE_NAME,
            )],
        );
        let mut provider = MemoryProvider::new();
        provider.insert(autoload_graph_id, autoload_bytes);
        server.add_provider(provider);
    }
    let skeleton = app.world.get::<SkeletonRef>(adopted_entity).unwrap().clone();
    let autoload_entity = app.world.spawn();
    app.world.insert(autoload_entity, skeleton.clone());
    app.world.insert(
        autoload_entity,
        Animator3D::new(autoload_graph_id, 0, &ParameterLayout::default()),
    );
    app.world.insert(autoload_entity, PoseOutput::new(1));
    app.world.insert(autoload_entity, SkinningData { matrices: Vec::new() });

    let missing_graph_id = AssetId::new();
    let missing_entity = app.world.spawn();
    app.world.insert(missing_entity, skeleton);
    app.world.insert(
        missing_entity,
        Animator3D::new(missing_graph_id, 0, &ParameterLayout::default()),
    );
    app.world.insert(missing_entity, PoseOutput::new(1));
    app.world.insert(missing_entity, SkinningData { matrices: Vec::new() });

    tick(&mut app, 0.25, FrameExecution::UpdateOnly);
    close(
        app.world.get::<PoseOutput>(adopted_entity).unwrap().local_transforms[0]
            .translation
            .x,
        0.25,
    );
    assert!(
        app.world
            .resource::<AssetServer>()
            .get_handle::<AnimationGraph3D>(missing_graph_id)
            .is_none()
    );
    assert!(
        app.world
            .resource::<AssetServer>()
            .get_handle::<AnimationGraph3D>(autoload_graph_id)
            .is_some()
    );

    finish_loads(&app);
    tick(&mut app, 0.25, FrameExecution::UpdateOnly);
    close(
        app.world.get::<PoseOutput>(autoload_entity).unwrap().local_transforms[0]
            .translation
            .x,
        0.25,
    );
}

#[test]
fn skeleton_asset_resolution_autoloads_catalog_and_skips_uncatalogued() {
    let ids = SceneIds::new();
    let (mut app, entity) = scene_with(AnimationUpdateMode::Frame, ids);

    let autoload_skeleton_id = AssetId::new();
    let mut skeleton = app
        .world
        .get::<SkeletonRef>(entity)
        .unwrap()
        .skeleton
        .get()
        .unwrap()
        .as_ref()
        .clone();
    skeleton.rest_pose[0].translation = Vec3::Y;
    let skeleton_bytes = crate::asset_codec::encode(&skeleton).expect("encode skeleton");
    {
        let mut server = app.world.resource_mut::<AssetServer>();
        crate::test_assets::add_asset_catalog(
            &mut server,
            &[(
                "project://assets/skeletons/autoload.acaciadata",
                autoload_skeleton_id,
                Skeleton3D::TYPE_NAME,
            )],
        );
        let mut provider = MemoryProvider::new();
        provider.insert(autoload_skeleton_id, skeleton_bytes);
        server.add_provider(provider);
    }

    let autoload_entity = app.world.spawn();
    app.world.insert(
        autoload_entity,
        SkeletonRef {
            skeleton: Handle::new(autoload_skeleton_id),
        },
    );
    app.world.insert(
        autoload_entity,
        Animator3D::new(AssetId::NIL, 0, &ParameterLayout::default()),
    );
    app.world.insert(autoload_entity, PoseOutput::new(1));
    app.world.insert(autoload_entity, SkinningData { matrices: Vec::new() });

    let missing_skeleton_id = AssetId::new();
    let missing_entity = app.world.spawn();
    app.world.insert(
        missing_entity,
        SkeletonRef {
            skeleton: Handle::new(missing_skeleton_id),
        },
    );
    app.world.insert(
        missing_entity,
        Animator3D::new(AssetId::NIL, 0, &ParameterLayout::default()),
    );
    app.world.insert(missing_entity, PoseOutput::new(1));
    app.world.insert(missing_entity, SkinningData { matrices: Vec::new() });

    tick(&mut app, 0.25, FrameExecution::UpdateOnly);
    assert!(
        app.world
            .resource::<AssetServer>()
            .get_handle::<Skeleton3D>(missing_skeleton_id)
            .is_none()
    );
    assert!(
        app.world
            .resource::<AssetServer>()
            .get_handle::<Skeleton3D>(autoload_skeleton_id)
            .is_some()
    );

    finish_loads(&app);
    tick(&mut app, 0.25, FrameExecution::UpdateOnly);
    assert_eq!(
        app.world.get::<PoseOutput>(autoload_entity).unwrap().local_transforms[0].translation,
        Vec3::Y
    );
}

#[test]
fn failed_montage_handle_ends_target_lost_while_loading_handle_waits_and_plays() {
    let ids = SceneIds::new();
    let (mut app, entity) = scene_with(AnimationUpdateMode::Frame, ids);
    let graph = AnimationGraph3D {
        skeleton_id: ids.skeleton,
        nodes: vec![
            GraphNode::RestPose { out: 0 },
            GraphNode::MontageSlot {
                slot_name: "upper".into(),
                source: 0,
                out: 1,
                mask: None,
            },
            GraphNode::Output { input: 1 },
        ],
        parameter_layout: ParameterLayout::default(),
        clip_references: vec![ids.clip],
        max_concurrent_poses: 2,
        state_size: 0,
        state_metadata: Vec::new(),
    };
    app.world
        .get_component_mut::<Animator3D>(entity)
        .unwrap()
        .set_graph_handle(loaded_as(ids.graph, graph));

    let failed_montage_id = AssetId::new();
    let loading_montage_id = AssetId::new();
    let instant = BlendParams {
        duration: 0.0,
        curve: Ease::Linear,
    };
    let montage = Montage3D {
        slot: "upper".into(),
        sections: vec![MontageSection3D {
            name: "only".into(),
            clip: ids.clip.into(),
            clip_start: 0.0,
            clip_end: 1.0,
            next_section: None,
            speed: 1.0,
            tags: Vec::new(),
        }],
        duration: 1.0,
        blend_in: instant,
        blend_out: instant,
        blend_out_trigger: 0.0,
        root_motion: false,
        interruption: Default::default(),
    };
    let montage_bytes = crate::asset_codec::encode(&montage).expect("encode montage");
    let loading_handle = {
        let server = app.world.resource_mut::<AssetServer>();
        let failed = server.load_from_bytes::<Montage3D>(failed_montage_id, b"corrupt");
        assert_eq!(failed.state(), AssetState::Failed);

        let handle = server.load_from_bytes::<Montage3D>(loading_montage_id, &montage_bytes);
        assert_eq!(handle.state(), AssetState::Loading);
        handle
    };

    let failed_play = app
        .world
        .get_component_mut::<Animator3D>(entity)
        .unwrap()
        .play_loaded_montage(
            &montage,
            failed_montage_id,
            MontagePlayOptions::new(SlotReplacement::Reject),
        );
    tick(&mut app, 0.25, FrameExecution::UpdateOnly);
    {
        let animator = app.world.get::<Animator3D>(entity).unwrap();
        assert_eq!(animator.query_playback(failed_play).result, PlaybackResult::TargetLost);
        assert!(!crate::engine::animator_is_montage_active(&animator, "upper"));
    }

    let loading_play = app
        .world
        .get_component_mut::<Animator3D>(entity)
        .unwrap()
        .play_loaded_montage(
            &montage,
            loading_montage_id,
            MontagePlayOptions::new(SlotReplacement::Reject),
        );
    tick(&mut app, 0.25, FrameExecution::UpdateOnly);
    {
        let animator = app.world.get::<Animator3D>(entity).unwrap();
        assert_eq!(animator.query_playback(loading_play).result, PlaybackResult::Active);
        assert!(crate::engine::animator_is_montage_active(&animator, "upper"));
    }

    app.world.resource::<AssetServer>().process_dependencies();
    assert_eq!(loading_handle.state(), AssetState::Loaded);

    tick(&mut app, 0.25, FrameExecution::UpdateOnly);
    close(
        app.world.get::<PoseOutput>(entity).unwrap().local_transforms[0]
            .translation
            .x,
        0.25,
    );
}

#[test]
fn animation_transform_propagate_resolves_parent_chains_and_stops_on_cycles() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(AnimationRuntimePlugin);

    let parent = app.world.spawn();
    app.world.insert(
        parent,
        Transform3D::identity().with_local_position(Vec3::new(1.0, 2.0, 3.0)),
    );
    app.world.insert(parent, WorldTransform3D::identity());

    let child = app.world.spawn();
    app.world.insert(child, Parent(parent));
    app.world.insert(
        child,
        Transform3D::identity().with_local_position(Vec3::new(4.0, 0.0, 0.0)),
    );
    app.world.insert(child, WorldTransform3D::identity());

    let cycle_a = app.world.spawn();
    let cycle_b = app.world.spawn();
    app.world.insert(cycle_a, Parent(cycle_b));
    app.world.insert(cycle_a, Transform3D::default());
    app.world.insert(cycle_a, WorldTransform3D::identity());
    app.world.insert(cycle_b, Parent(cycle_a));
    app.world.insert(cycle_b, Transform3D::default());
    app.world.insert(cycle_b, WorldTransform3D::identity());

    tick(&mut app, 0.1, FrameExecution::UpdateOnly);

    let child_global = app.world.get::<WorldTransform3D>(child).unwrap();
    close(child_global.position().x, 5.0);
    close(child_global.position().y, 2.0);
    close(child_global.position().z, 3.0);
}
