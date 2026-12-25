use super::*;
use acacia_scripting_core::ffi::world_ptr::{WorldScope, enter_world};
use acacia_scripting_core::script_commands::{enter_deferred, exit_deferred};

struct Context;
impl Drop for Context {
    fn drop(&mut self) {
        exit_deferred();
        acacia_scripting_ffi::domain_commands::clear_domain_commands();
    }
}

#[test]
fn evaluated_diagnostics_copy_only_with_sufficient_capacity() {
    crate::register();
    use acacia_animation_core::ParameterLayout;
    use acacia_animation3d::components::{PoseOutput, SkeletonRef};
    use acacia_animation3d::graph::node::GraphNode;
    use acacia_animation3d::{AnimationRuntimePlugin, BoneTransform, SkinningData, engine};
    use acacia_app::{App, MinimalPlugins};
    use acacia_core::AssetId;
    use acacia_loader::Handle;
    let _context = Context;
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(AnimationRuntimePlugin);
    let skeleton = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&skeleton);
    assert!(acacia_loader::engine::handle_set_loaded(
        &skeleton,
        engine::skeleton_new(
            vec!["root".into()],
            vec![-1],
            vec![BoneTransform::IDENTITY],
            vec![glam::Mat4::IDENTITY]
        )
    ));
    let graph = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&graph);
    assert!(acacia_loader::engine::handle_set_loaded(
        &graph,
        engine::graph_new(
            skeleton.id(),
            vec![GraphNode::RestPose { out: 0 }, GraphNode::Output { input: 0 }],
            ParameterLayout::default(),
            vec![],
            1,
            0,
            vec![],
        )
    ));
    let graph_id = graph.id();
    let entity = app.world.spawn();
    app.world.insert(entity, SkeletonRef { skeleton });
    app.world.insert(entity, engine::animator_from_graph_handle(graph));
    app.world.insert(entity, PoseOutput::new(1));
    app.world.insert(entity, SkinningData { matrices: vec![] });
    app.world.insert(entity, AnimatorDebug3D::default());
    app.schedule
        .run_frame(&mut app.world, acacia_ecs::FrameExecution::UpdateOnly);
    // SAFETY: Null size probe and writable, in-scope buffers of the stated lengths.
    enter_world(&mut app.world, |_| unsafe {
        let length = -acacia_animator3d_diagnostics(entity.into(), std::ptr::null_mut(), 0);
        assert!(length > 0);
        let mut bytes = vec![0xCD; length as usize + 1];
        assert_eq!(
            acacia_animator3d_diagnostics(entity.into(), bytes.as_mut_ptr(), length - 1),
            -length
        );
        assert!(bytes.iter().all(|byte| *byte == 0xCD));
        assert_eq!(
            acacia_animator3d_diagnostics(entity.into(), bytes.as_mut_ptr(), length),
            length
        );
        assert_eq!(bytes[length as usize], 0xCD);
        let record: acacia_animation3d::AnimatorDebugSnapshot =
            serde_json::from_slice(&bytes[..length as usize]).unwrap();
        assert_eq!(record.graph, graph_id);
        assert!(record.clips.is_empty());
    })
    .expect("no world is bound");
}

#[test]
fn budgets_and_cadence_round_trip_direct_and_deferred() {
    crate::register();
    let _context = Context;
    let mut world = World::new();
    world.insert_resource(ClipStreamingBudget::default());
    world.insert_resource(AnimationEvaluationCadence::default());
    world.insert_resource(ClipStreamingStats {
        referenced_bytes: 8_000_000_000,
        evicted_segments: 11,
        ..Default::default()
    });
    // SAFETY: All pointers address initialized, in-scope test storage.
    enter_world(&mut world, |scope| unsafe {
        assert_eq!(acacia_animation_set_streaming_budget(0.75, 23), StatusCode::Ok);
        let mut budget = FfiClipStreamingBudget {
            lookahead_seconds: 0.0,
            max_prefetch_segments: 0,
        };
        assert_eq!(
            acacia_animation_get_streaming_budget(Out::from(&mut budget)),
            StatusCode::Ok
        );
        assert_eq!((budget.lookahead_seconds, budget.max_prefetch_segments), (0.75, 23));
        let mut stats = FfiClipStreamingStats {
            referenced_bytes: 0,
            evicted_segments: 0,
            referenced_segments: 0,
            prefetch_segments: 0,
            refused_prefetches: 0,
            loading_segments: 0,
        };
        assert_eq!(acacia_animation_streaming_stats(Out::from(&mut stats)), StatusCode::Ok);
        assert_eq!((stats.referenced_bytes, stats.evicted_segments), (8_000_000_000, 11));
        enter_deferred();
        assert_eq!(acacia_animation_set_streaming_budget(0.5, 2), StatusCode::Ok);
        assert_eq!(acacia_animation_set_cadence([1, 3, 7].as_ptr(), 3), StatusCode::Ok);
        let prefetch = |scope: &mut WorldScope| {
            scope.with_mut(|world| world.resource::<ClipStreamingBudget>().max_prefetch_segments)
        };
        assert_eq!(prefetch(scope), 23);
        let commands = acacia_scripting_ffi::domain_commands::take_domain_commands();
        exit_deferred();
        scope.with_mut(|world| acacia_scripting_ffi::domain_commands::apply_domain_commands(world, commands));
        assert_eq!(prefetch(scope), 2);
        let mut buffer = [99; 4];
        let mut count = 0;
        assert_eq!(
            acacia_animation_get_cadence(buffer.as_mut_ptr(), 4, Out::from(&mut count)),
            StatusCode::Ok
        );
        assert_eq!(count, 3);
        assert_eq!(buffer, [1, 3, 7, 99]);
        assert_eq!(
            acacia_animation_get_cadence(buffer.as_mut_ptr(), 2, Out::from(&mut count)),
            StatusCode::InvalidArgument
        );
        assert_eq!((count, buffer), (3, [1, 3, 7, 99]));
        assert_eq!(
            acacia_animation_get_cadence(std::ptr::null_mut(), 0, Out::from(&mut count)),
            StatusCode::Ok
        );
        assert_eq!(count, 3);
        assert_eq!(
            acacia_animation_get_cadence(std::ptr::null_mut(), 4, Out::from(&mut count)),
            StatusCode::InvalidArgument
        );
        assert_eq!(count, 3);
        assert_eq!(
            acacia_animation_set_cadence([0].as_ptr(), 1),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_animation_set_streaming_budget(f32::NAN, 0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_animation_set_streaming_budget(-1.0, 0),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_animation_set_cadence(std::ptr::null(), 1),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_animation_set_cadence(std::ptr::null(), 257),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_animation_set_cadence(std::ptr::null(), 0), StatusCode::Ok);
    })
    .expect("no world is bound");
}

#[test]
fn unavailable_resources_and_invalid_outputs_are_not_fabricated() {
    crate::register();
    let _context = Context;
    let mut world = World::new();
    // SAFETY: Deliberate null probes; non-null outputs are in-scope values.
    enter_world(&mut world, |_| unsafe {
        let mut budget = FfiClipStreamingBudget {
            lookahead_seconds: 0.0,
            max_prefetch_segments: 0,
        };
        assert_eq!(
            acacia_animation_get_streaming_budget(Out::from(&mut budget)),
            StatusCode::NotReady
        );
        assert_eq!(
            acacia_animation_get_streaming_budget(Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_animation_streaming_stats(Out::null()),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_animation_get_cadence(std::ptr::null_mut(), 0, Out::null()),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}

#[test]
fn diagnostics_are_opt_in_and_validate_the_animator_lifetime() {
    crate::register();
    let _context = Context;
    let mut world = World::new();
    let entity = world.spawn();
    world.insert(
        entity,
        acacia_animation3d::engine::animator_new(
            acacia_core::AssetId::NIL,
            0,
            &acacia_animation_core::ParameterLayout::default(),
        ),
    );
    // SAFETY: Context is live; null buffers are documented size probes.
    enter_world(&mut world, |scope| unsafe {
        assert_eq!(acacia_animator3d_diagnostics(entity.into(), std::ptr::null_mut(), 0), 0);
        let debug = |scope: &mut WorldScope| {
            scope.with_mut(|world| {
                world
                    .get_component::<AnimatorDebug3D>(entity)
                    .map(|debug| debug.candidate_count)
            })
        };
        assert_eq!(debug(scope), None);
        enter_deferred();
        assert_eq!(
            acacia_animator3d_configure_diagnostics(entity.into(), 5),
            StatusCode::Ok
        );
        let commands = acacia_scripting_ffi::domain_commands::take_domain_commands();
        exit_deferred();
        scope.with_mut(|world| acacia_scripting_ffi::domain_commands::apply_domain_commands(world, commands));
        assert_eq!(debug(scope), Some(5));
        assert_eq!(
            acacia_animator3d_configure_diagnostics(entity.into(), 257),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_animator3d_configure_diagnostics(entity.into(), -1),
            StatusCode::Ok
        );
        assert_eq!(debug(scope), None);
        scope.with_mut(|world| world.despawn(entity));
        assert_eq!(
            acacia_animator3d_configure_diagnostics(entity.into(), 5),
            StatusCode::EntityDead
        );
        assert_eq!(
            acacia_animator3d_diagnostics(entity.into(), std::ptr::null_mut(), 0),
            i32::MIN
        );
    })
    .expect("no world is bound");
}
