use super::streaming::{logged, simulation, tag_events, visible};
use super::*;
use crate::clip_source::ClipStreamingStats;
use crate::montage::BlendParams;
use crate::montage::Montage3D;
use crate::montage::MontageSection3D;
use acacia_curve::Ease;

mod support;
use support::*;

#[test]
fn travel_prefetch_holds_the_next_segment_only_near_the_crossing() {
    let ids = SceneIds::new();
    let (mut app, entity) = scene_with(AnimationUpdateMode::Frame, ids);
    let mut server = app.world.resource_mut::<AssetServer>();
    let baked = segment(&mut server, ids.clip, ids.clip, 0.5);
    serve(&mut server, &baked.segments, None);
    let [first, second] = [&baked.segments[0], &baked.segments[1]];
    for frame in 1..=4 {
        tick(&mut app, 0.1, FrameExecution::UpdateOnly);
        let stats = streaming_stats(&app);
        finish_loads(&app);
        close(cursor(&app, entity), frame as f32 * 0.1);
        // A quarter second of travel at this speed first reaches the boundary
        // at 0.5 from the cursor at 0.3.
        if frame < 3 {
            assert_eq!(stats.prefetch_segments, 0, "frame {frame}");
            assert!(segment_handle(&app, second.id).is_none(), "frame {frame}");
            continue;
        }
        assert!(referenced(&app, second.id), "frame {frame}");
        assert_eq!(segment_handle(&app, second.id).unwrap().state(), AssetState::Loaded);
        let expected = ClipStreamingStats {
            referenced_segments: 2,
            referenced_bytes: (first.bytes.len() + second.bytes.len()) as u64,
            prefetch_segments: 1,
            refused_prefetches: 0,
            loading_segments: 0,
            evicted_segments: 0,
        };
        assert_eq!(settled_streaming_stats(&mut app), expected, "frame {frame}");
        assert_eq!(
            (
                stats.referenced_segments,
                stats.prefetch_segments,
                stats.refused_prefetches,
                stats.evicted_segments,
            ),
            (2, 1, 0, 0),
            "frame {frame}"
        );
        // The request frame may publish before the provider finishes. The
        // next frame must publish the completed load without another request.
        assert!(stats.loading_segments <= 1, "frame {frame}: {stats:?}");
        assert!(
            (first.bytes.len() as u64..=expected.referenced_bytes).contains(&stats.referenced_bytes),
            "frame {frame}: {stats:?}"
        );
        if frame == 4 {
            assert_eq!(stats, expected, "frame {frame}");
        }
    }
}

#[test]
fn a_prefetch_waiting_on_its_load_is_ready_on_the_crossing_frame() {
    let ids = SceneIds::new();
    let (mut app, entity) = scene_with(AnimationUpdateMode::Frame, ids);
    let mut server = app.world.resource_mut::<AssetServer>();
    let baked = segment(&mut server, ids.clip, ids.clip, 0.5);
    load_segment(&mut server, &baked.segments[0], None);
    serve(&mut server, &baked.segments[1..], Some(ids.clip));
    let second = baked.segments[1].id;
    let logs = logged(|| {
        for frame in 1..=4 {
            tick(&mut app, 0.1, FrameExecution::UpdateOnly);
            // Requested from 0.3, the next segment loads in the dependency pass.
            let loading = streaming_stats(&app).loading_segments;
            assert_eq!(loading, u32::from(frame == 3), "frame {frame}");
            finish_loads(&app);
        }
        close(cursor(&app, entity), 0.4);
        assert_eq!(
            segment_handle(&app, second).map(|handle| handle.state()),
            Some(AssetState::Loaded)
        );
        tick(&mut app, 0.1, FrameExecution::UpdateOnly);
        finish_loads(&app);
    });
    close(cursor(&app, entity), 0.5);
    let pose = &app.world.get::<PoseOutput>(entity).unwrap().local_transforms;
    close(pose[0].translation.x, 0.5);
    assert!(!waits_for_streaming(&logs), "{logs:?}");
}

#[test]
fn travel_runs_backward_and_wraps_loops_but_stops_at_once_clip_ends() {
    let ids = SceneIds::new();
    let (mut app, entity) = scene_with(AnimationUpdateMode::Frame, ids);
    let mut server = app.world.resource_mut::<AssetServer>();
    let baked = segment(&mut server, ids.clip, ids.clip, 0.25);
    serve(&mut server, &baked.segments, None);
    set_budget(&mut app, 0.3, 256);
    tick(&mut app, 1.3, FrameExecution::UpdateOnly);
    finish_loads(&app);
    assert_eq!(requests(&app, entity), 1, "a once clip ends at its last segment");
    app.world.get_component_mut::<Animator3D>(entity).unwrap().speed = -1.0;
    tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    finish_loads(&app);
    close(cursor(&app, entity), 1.2);
    assert_eq!(requests(&app, entity), 1, "clip time waits out the overshoot");
    tick(&mut app, 0.3, FrameExecution::UpdateOnly);
    finish_loads(&app);
    close(cursor(&app, entity), 0.9);
    assert!(referenced(&app, baked.segments[2].id));
    assert_eq!(requests(&app, entity), 2);

    let ids = SceneIds::new();
    let (mut app, entity) = scene_with(AnimationUpdateMode::Frame, ids);
    let mut server = app.world.resource_mut::<AssetServer>();
    set_loop_mode(&server, ids.clip, LoopMode::Loop);
    let baked = segment(&mut server, ids.clip, ids.clip, 0.25);
    serve(&mut server, &baked.segments, None);
    tick(&mut app, 0.9, FrameExecution::UpdateOnly);
    finish_loads(&app);
    assert!(referenced(&app, baked.segments[0].id));
    assert_eq!(requests(&app, entity), 2, "a looping clip wraps to its start");
}

#[test]
fn backward_travel_from_a_looping_clip_start_wraps_to_its_last_segment() {
    let ids = SceneIds::new();
    let (mut app, entity) = scene_with(AnimationUpdateMode::Frame, ids);
    let mut server = app.world.resource_mut::<AssetServer>();
    set_loop_mode(&server, ids.clip, LoopMode::Loop);
    let baked = segment(&mut server, ids.clip, ids.clip, 0.25);
    serve(&mut server, &baked.segments, None);
    set_budget(&mut app, 0.3, 256);
    tick(&mut app, 0.2, FrameExecution::UpdateOnly);
    finish_loads(&app);
    let last = baked.segments.last().unwrap().id;
    assert!(!referenced(&app, last));
    app.world.get_component_mut::<Animator3D>(entity).unwrap().speed = -1.0;
    tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    finish_loads(&app);
    close(cursor(&app, entity), 0.1);
    assert!(referenced(&app, last), "0.3 back from 0.1 wraps past the start");
}

#[test]
fn a_later_state_clip_start_stays_held_while_the_first_state_plays() {
    let ids = SceneIds::new();
    let next = AssetId::new();
    let (graph, offset) = two_states(ids, next);
    let [(mut streaming, a), (mut resident, b)] = [(); 2].map(|()| {
        let (mut app, entity) = scene_with(AnimationUpdateMode::Frame, ids);
        set_graph(&mut app, entity, ids, graph.clone());
        (app, entity)
    });
    let mut server = streaming.world.resource_mut::<AssetServer>();
    let baked = segment(&mut server, ids.clip, next, 0.5);
    serve(&mut server, &baked.segments, Some(ids.clip));
    let mut server = resident.world.resource_mut::<AssetServer>();
    for pose in &segment(&mut server, ids.clip, next, 0.5).segments {
        load_segment(&mut server, pose, None);
    }
    let start = baked.segments[0].id;
    let mut entered = false;
    for frame in 0..16 {
        let logs = logged(|| {
            for app in [&mut streaming, &mut resident] {
                tick(app, 0.1, FrameExecution::UpdateOnly);
                finish_loads(app);
            }
        });
        if frame == 0 {
            follow_first_state(&mut streaming, a, 3, 1, FollowOnOptions::default());
            follow_first_state(&mut resident, b, 3, 1, FollowOnOptions::default());
        }
        let state = current_state(&streaming, a, offset);
        assert_eq!(current_state(&resident, b, offset), state, "frame {frame}");
        assert_eq!(visible(&streaming, a), visible(&resident, b), "frame {frame}");
        if state == 0 {
            // The second state's clip does not run until the state is
            // entered, which restarts it at the start segment held here.
            assert!(referenced(&streaming, start), "frame {frame}");
        } else if !entered {
            entered = true;
            assert!(!waits_for_streaming(&logs), "frame {frame}: {logs:?}");
        }
    }
    assert!(entered, "the second state is entered");
}

#[test]
fn a_blend_space_entry_start_is_loaded_before_the_parameter_selects_it() {
    let ids = SceneIds::new();
    let next = AssetId::new();
    let graph = blend_space(ids, next);
    let blend = graph.float("blend").expect("the graph declares blend");
    let [(mut streaming, a), (mut resident, b)] = [(); 2].map(|()| {
        let (mut app, entity) = scene_with(AnimationUpdateMode::Frame, ids);
        set_graph(&mut app, entity, ids, graph.clone());
        (app, entity)
    });
    let mut server = streaming.world.resource_mut::<AssetServer>();
    let baked = segment(&mut server, ids.clip, next, 0.5);
    serve(&mut server, &baked.segments, Some(ids.clip));
    let mut server = resident.world.resource_mut::<AssetServer>();
    for pose in &segment(&mut server, ids.clip, next, 0.5).segments {
        load_segment(&mut server, pose, None);
    }
    for (app, entity) in [(&mut streaming, a), (&mut resident, b)] {
        tick(app, 0.1, FrameExecution::UpdateOnly);
        finish_loads(app);
        let mut animator = app.world.get_component_mut::<Animator3D>(entity).unwrap();
        assert!(animator.set_float(&blend, 1.0));
    }
    assert!(referenced(&streaming, baked.segments[0].id));
    let logs = logged(|| {
        tick(&mut streaming, 0.1, FrameExecution::UpdateOnly);
        finish_loads(&streaming);
        tick(&mut resident, 0.1, FrameExecution::UpdateOnly);
        finish_loads(&resident);
    });
    assert!(!waits_for_streaming(&logs), "{logs:?}");
    assert_eq!(visible(&streaming, a), visible(&resident, b));
}

#[test]
fn an_active_montage_holds_the_start_of_its_next_section() {
    let ids = SceneIds::new();
    let (mut app, entity) = scene_with(AnimationUpdateMode::Frame, ids);
    let next = AssetId::new();
    let montage_id = AssetId::new();
    let section = |name: &str, clip: AssetId, next_section: Option<&str>| MontageSection3D {
        name: name.into(),
        clip: clip.into(),
        clip_start: 0.0,
        clip_end: 1.0,
        next_section: next_section.map(Into::into),
        speed: 1.0,
        tags: Vec::new(),
    };
    let instant = BlendParams {
        duration: 0.0,
        curve: Ease::Linear,
    };
    let montage = Montage3D {
        slot: "upper".into(),
        sections: vec![
            section("first", ids.clip, Some("second")),
            section("second", next, None),
        ],
        duration: 2.0,
        blend_in: instant,
        blend_out: instant,
        blend_out_trigger: 0.0,
        root_motion: false,
        interruption: Default::default(),
    };
    let mut server = app.world.resource_mut::<AssetServer>();
    let baked = segment(&mut server, ids.clip, next, 0.5);
    serve(&mut server, &baked.segments, None);
    crate::test_assets::load(&mut server, montage_id, &montage);
    let graph = AnimationGraph3D {
        skeleton_id: ids.skeleton,
        nodes: vec![
            GraphNode::SampleClip {
                clip: ids.clip.into(),
                cursor_offset: 0,
                speed_param: None,
                out: 0,
            },
            GraphNode::MontageSlot {
                slot_name: "upper".into(),
                source: 0,
                out: 1,
                mask: None,
            },
            GraphNode::Output { input: 1 },
        ],
        parameter_layout: ParameterLayout::default(),
        clip_references: vec![ids.clip, next],
        max_concurrent_poses: 2,
        state_size: 4,
        state_metadata: Vec::new(),
    };
    let mut animator = app.world.get_component_mut::<Animator3D>(entity).unwrap();
    animator.set_graph_handle(loaded_as(ids.graph, graph));
    animator.play_loaded_montage(
        &montage,
        montage_id,
        crate::montage::MontagePlayOptions::new(acacia_animation_core::SlotReplacement::BlendOut),
    );
    for frame in 0..5 {
        tick(&mut app, 0.1, FrameExecution::UpdateOnly);
        finish_loads(&app);
        let animator = app.world.get::<Animator3D>(entity).unwrap();
        assert_eq!(animator.montage_instances()["upper"].current_section, 0);
        assert!(referenced(&app, baked.segments[0].id), "frame {frame}");
    }
}

#[test]
fn the_budget_admits_the_nearest_travel_before_entry_segments() {
    for max in [0, 1] {
        let ids = SceneIds::new();
        let next = AssetId::new();
        let (mut app, entity) = scene_with(AnimationUpdateMode::Frame, ids);
        set_graph(&mut app, entity, ids, blend_space(ids, next));
        let mut server = app.world.resource_mut::<AssetServer>();
        let copy = segment(&mut server, ids.clip, next, 0.25);
        let baked = segment(&mut server, ids.clip, ids.clip, 0.25);
        serve(&mut server, baked.segments.iter().chain(&copy.segments), None);
        set_budget(&mut app, 0.6, max);
        // From 0.1 the cursor travels 0.6 s into the second and third
        // segments; the unselected blend entry starts in its first.
        tick(&mut app, 0.1, FrameExecution::UpdateOnly);
        finish_loads(&app);
        let stats = streaming_stats(&app);
        assert!(referenced(&app, baked.segments[0].id), "max {max}");
        assert_eq!(referenced(&app, baked.segments[1].id), max == 1);
        assert!(!referenced(&app, baked.segments[2].id), "max {max}");
        assert!(!referenced(&app, copy.segments[0].id), "max {max}");
        assert_eq!(requests(&app, entity), 1 + max as usize);
        assert_eq!(stats.referenced_segments, 1 + max, "max {max}");
        assert_eq!(stats.prefetch_segments, max, "max {max}");
        assert_eq!(stats.refused_prefetches, 3 - max, "max {max}");
    }
}

#[test]
fn prefetching_never_changes_simulation() {
    let ids = SceneIds::new();
    let next = AssetId::new();
    let (graph, _) = two_states(ids, next);
    let mut twins = [256, 0].map(|max| {
        let (mut app, entity) = scene_with(AnimationUpdateMode::Frame, ids);
        set_graph(&mut app, entity, ids, graph.clone());
        let mut server = app.world.resource_mut::<AssetServer>();
        let copy = segment(&mut server, ids.clip, next, 0.5);
        let baked = segment(&mut server, ids.clip, ids.clip, 0.5);
        serve(&mut server, baked.segments.iter().chain(&copy.segments), Some(ids.clip));
        set_budget(&mut app, 0.25, max);
        (app, entity)
    });
    let mut shown_early = false;
    for frame in 0..20 {
        for (app, entity) in &mut twins {
            tick(app, 0.1, FrameExecution::UpdateOnly);
            finish_loads(app);
            if frame == 0 {
                follow_first_state(app, *entity, 3, 1, FollowOnOptions::default());
            }
        }
        let [(on, a), (off, b)] = &mut twins;
        assert_eq!(simulation(on, *a), simulation(off, *b), "frame {frame}");
        assert_eq!(tag_events(on), tag_events(off), "frame {frame}");
        shown_early |= visible(on, *a) != visible(off, *b);
    }
    assert!(shown_early, "the prefetching twin shows segments the other waits for");
}

#[test]
fn passed_and_reimported_segments_stay_evictable() {
    let ids = SceneIds::new();
    let (mut app, _) = scene_with(AnimationUpdateMode::Frame, ids);
    let mut server = app.world.resource_mut::<AssetServer>();
    // Held so that eviction cannot remove the clip header itself.
    let header = server.get_handle::<AnimationClip3D>(ids.clip).unwrap();
    let resident = header.get().unwrap();
    let old = resident.segmented(ids.clip, "", 0.25).unwrap();
    let new = resident.segmented(ids.clip, "reimport", 0.25).unwrap();
    serve(&mut server, old.segments.iter().chain(&new.segments), None);
    assert!(acacia_loader::engine::handle_reload_with(&header, old.clip));
    for _ in 0..6 {
        tick(&mut app, 0.1, FrameExecution::UpdateOnly);
        finish_loads(&app);
    }
    let passed = old.segments[1].id;
    assert!(!referenced(&app, passed));
    {
        let server = app.world.resource::<AssetServer>();
        server.update_eviction_pool();
        assert_eq!(server.run_eviction(0), vec![passed]);
    }

    assert!(acacia_loader::engine::handle_reload_with(&header, new.clip));
    tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    finish_loads(&app);
    let server = app.world.resource::<AssetServer>();
    server.update_eviction_pool();
    server.run_eviction(0);
    for segment in &old.segments {
        assert!(server.get_handle::<ClipSegment>(segment.id).is_none());
    }
    assert!(referenced(&app, new.segments[2].id));
}

#[test]
fn fixed_prefetches_take_the_shared_budget_first() {
    let ids = SceneIds::new();
    let (mut app, fixed) = scene_with(AnimationUpdateMode::Fixed, ids);
    app.world.resource_mut::<FixedTimestep>().fixed_delta_secs = 0.125;
    set_budget(&mut app, 0.3, 1);
    let next = AssetId::new();
    let mut server = app.world.resource_mut::<AssetServer>();
    let copy = segment(&mut server, ids.clip, next, 0.5);
    let baked = segment(&mut server, ids.clip, ids.clip, 0.5);
    serve(&mut server, baked.segments.iter().chain(&copy.segments), None);
    let mut animator = app.world.get::<Animator3D>(fixed).unwrap().clone();
    let mut graph = animator.graph_instance.graph.get().unwrap().as_ref().clone();
    graph.nodes[0] = GraphNode::SampleClip {
        clip: next.into(),
        cursor_offset: 0,
        speed_param: None,
        out: 0,
    };
    graph.clip_references = vec![next];
    animator.update_mode = AnimationUpdateMode::Frame;
    animator.set_graph_handle(loaded(graph));
    let skeleton = app.world.get::<SkeletonRef>(fixed).unwrap().clone();
    let frame_entity = app.world.spawn();
    app.world.insert(frame_entity, skeleton);
    app.world.insert(frame_entity, animator);
    app.world.insert(frame_entity, PoseOutput::new(1));
    app.world.insert(frame_entity, SkinningData { matrices: Vec::new() });
    for frame in 1..=6 {
        tick(&mut app, 0.125, FrameExecution::UpdateOnly);
        finish_loads(&app);
        let stats = streaming_stats(&app);
        assert!(stats.prefetch_segments <= 1, "frame {frame}: {stats:?}");
        if frame == 2 {
            // Both cursors now reach their boundary within the lookahead, and
            // the fixed pass runs first.
            close(cursor(&app, fixed), 0.25);
            close(cursor(&app, frame_entity), 0.25);
            assert!(referenced(&app, baked.segments[1].id));
            assert!(!referenced(&app, copy.segments[1].id));
            assert_eq!(stats.prefetch_segments, 1);
            assert!(stats.refused_prefetches >= 1, "{stats:?}");
        }
    }
}
