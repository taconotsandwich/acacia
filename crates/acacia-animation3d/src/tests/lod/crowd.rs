use super::*;
use acacia_app::{App, MinimalPlugins};
use acacia_ecs::{IntoSystem, System};

#[test]
fn shared_bindings_keep_entity_clocks_parameters_and_lod_switches_independent() {
    let (skeleton, graph, server) = workload::workload(64);
    let skeleton = Arc::new(skeleton);
    let graph_handle = acacia_loader::Handle::new(AssetId::new());
    graph_handle.set_loading();
    assert!(graph_handle.set_loaded(graph.clone()));
    let skeleton_handle = server.get_handle::<Skeleton>(graph.skeleton_id).unwrap();
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_resource(server);
    // Every level evaluates every run, as the independent twins do.
    app.add_resource(AnimationEvaluationCadence {
        frame_intervals: vec![1],
    });
    app.add_plugin(crate::AnimationRuntimePlugin);
    app.world
        .resource_mut::<Time>()
        .advance_seconds_before_schedule(0.125);
    let mut entities = Vec::new();
    let mut independent = Vec::new();
    for index in 0..32 {
        let entity = app.world.spawn();
        let mut animator = Animator3D::from_graph_handle(graph_handle.clone());
        animator.lod_level = 1 + index % 2;
        animator.speed = 0.5 + index as f32 / 32.0;
        animator.parameters.floats[0] = index as f32 / 32.0;
        independent.push((
            animator.clone(),
            AnimationEntityEvaluationScratch::default(),
        ));
        app.world.insert(entity, animator);
        app.world.insert(
            entity,
            SkeletonRef {
                skeleton: skeleton_handle.clone(),
            },
        );
        app.world.insert(entity, PoseOutput::new(64));
        app.world.insert(
            entity,
            SkinningData {
                matrices: Vec::new(),
            },
        );
        entities.push(entity);
    }
    let mut system = animation_evaluate::<false>.into_system();
    system.initialize(&mut app.world);
    for tick in 0..3 {
        if tick == 2 {
            for (index, &entity) in entities.iter().enumerate() {
                app.world
                    .get_component_mut::<Animator3D>(entity)
                    .unwrap()
                    .reset_graph_state();
                independent[index].0.reset_graph_state();
                independent[index]
                    .0
                    .sync_to_graph(&graph_handle.get().unwrap());
            }
        }
        if tick == 1 {
            for (index, &entity) in entities.iter().enumerate() {
                let level = 2 - (index % 2) as u8;
                app.world
                    .get_component_mut::<Animator3D>(entity)
                    .unwrap()
                    .lod_level = level;
                independent[index].0.lod_level = level;
            }
        }
        system.run(&mut app.world);
        for (index, &entity) in entities.iter().enumerate() {
            let (animator, scratch) = &mut independent[index];
            let (pose, skinning) = evaluate(
                &skeleton,
                &graph,
                animator,
                scratch,
                Some(&app.world.resource::<AssetServer>()),
            );
            assert_eq!(
                app.world
                    .get::<PoseOutput>(entity)
                    .unwrap()
                    .local_transforms,
                pose.local_transforms
            );
            assert_eq!(
                app.world.get::<SkinningData>(entity).unwrap().matrices,
                skinning.matrices
            );
            assert_eq!(
                app.world
                    .get::<Animator3D>(entity)
                    .unwrap()
                    .graph_instance
                    .state,
                animator.graph_instance.state
            );
        }
        let cache = app.world.resource::<AnimationEvaluationCache>();
        assert_eq!(cache.bindings.entries.len(), 2);
        for &entity in &entities {
            assert!(
                app.world
                    .get::<Animator3D>(entity)
                    .unwrap()
                    .graph_instance
                    .runtime
                    .pose_bones
                    .is_some()
            );
        }
        for index in 2..entities.len() {
            assert!(Arc::ptr_eq(
                cache.entries[&entities[index]].binding.as_ref().unwrap(),
                cache.entries[&entities[index % 2]]
                    .binding
                    .as_ref()
                    .unwrap(),
            ));
        }
    }
    for entity in entities {
        assert!(app.world.despawn(entity));
    }
    system.run(&mut app.world);
    let cache = app.world.resource::<AnimationEvaluationCache>();
    assert!(cache.entries.is_empty());
    assert!(cache.bindings.entries.is_empty());
}

#[test]
fn asset_replacement_rebinds_and_releases_old_immutable_layouts() {
    let (skeleton, graph, _) = workload::workload(64);
    let skeleton = Arc::new(skeleton);
    let graph = Arc::new(graph);
    let mut bindings = AnimationBindingCache::default();
    let source = AnimationBindingSource {
        server: None,
        skeleton_id: graph.skeleton_id,
        entity: None,
        ragdoll: None,
    };
    let first = bindings.resolve(source, &skeleton, &graph, 1);
    let other = bindings.resolve(source, &skeleton, &graph, 1);
    assert!(Arc::ptr_eq(&first, &other));
    let mut changed = skeleton.as_ref().clone();
    changed.bone_lods[0].required_bones = vec![63];
    let changed = Arc::new(changed);
    let replacement = bindings.resolve(source, &changed, &graph, 1);
    assert!(!Arc::ptr_eq(&first, &replacement));
    assert_ne!(
        first.as_ref().as_ref().unwrap().bones,
        replacement.as_ref().as_ref().unwrap().bones
    );
    let changed_graph = Arc::new(graph.as_ref().clone());
    let reloaded_graph = bindings.resolve(source, &changed, &changed_graph, 1);
    assert!(!Arc::ptr_eq(&replacement, &reloaded_graph));
    let old_skeleton = Arc::downgrade(&skeleton);
    drop(skeleton);
    bindings.release_unused();
    assert!(old_skeleton.upgrade().is_some());
    drop(first);
    drop(other);
    bindings.release_unused();
    assert!(old_skeleton.upgrade().is_none());
    drop(replacement);
    drop(reloaded_graph);
    bindings.release_unused();
    assert!(bindings.entries.is_empty());
}
