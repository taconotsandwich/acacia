use super::streaming::{logged, simulation, tag_events, visible};
use super::*;
use crate::clip::streaming::SegmentedClip;
use crate::clip_source::{ClipStreamingBudget, ClipStreamingStats};
use crate::graph::descriptor::*;
use crate::montage::{BlendCurve, BlendParams, Montage, MontageSection};
use acacia_loader::MemoryProvider;

/// Split the loaded clip `source` into `seconds`-long pose segments owned by
/// `owner`. The segmented clip replaces `source` when both are the same asset,
/// and is loaded as a new clip otherwise.
fn segment(
    server: &mut AssetServer,
    source: AssetId,
    owner: AssetId,
    seconds: f32,
) -> SegmentedClip {
    let handle = server.get_handle::<AnimationClip3D>(source).unwrap();
    let baked = handle.get().unwrap().segmented(owner, "", seconds).unwrap();
    if owner == source {
        assert!(handle.reload_with(baked.clip.clone()));
    } else {
        crate::test_assets::load(server, owner, &baked.clip);
    }
    baked
}

/// Serve `segments` from memory when requested. With `waits_for`, each load
/// stays loading until the next dependency pass. Once per app: the first
/// memory provider answers for every group.
fn serve<'a>(
    server: &mut AssetServer,
    segments: impl IntoIterator<Item = &'a BakedClipSegment>,
    waits_for: Option<AssetId>,
) {
    let dependencies = waits_for
        .map(|id| format!("dependencies = ['{id}']\n"))
        .unwrap_or_default();
    let mut catalog =
        String::from("schema = 1\n[[groups]]\nid = 1\nfile = 'group.bin'\ncompression = 'none'\n");
    let mut provider = MemoryProvider::new();
    let mut offset = 0;
    for segment in segments {
        let size = segment.bytes.len();
        catalog.push_str(&format!(
            "[[entries]]\nasset_id = '{id}'\ntype_name = '{}'\ncontent_group = 1\n\
            offset = {offset}\ncompressed_size = {size}\nuncompressed_size = {size}\n\
            {dependencies}keys = ['project://assets/{id}.acaciadata']\n",
            ClipSegment::TYPE_NAME,
            id = segment.id,
        ));
        provider.insert(segment.id, segment.bytes.clone());
        offset += size;
    }
    server.add_catalog(TomlCatalog::from_toml(&catalog).unwrap());
    server.add_provider(provider);
}

fn set_loop_mode(server: &AssetServer, clip: AssetId, mode: LoopMode) {
    let handle = server.get_handle::<AnimationClip3D>(clip).unwrap();
    let mut value = handle.get().unwrap().as_ref().clone();
    value.loop_mode = mode;
    assert!(handle.reload_with(value));
}

fn set_graph(app: &mut App, entity: Entity, ids: SceneIds, graph: AnimationGraph) {
    app.world
        .get_component_mut::<Animator3D>(entity)
        .unwrap()
        .set_graph_handle(loaded_as(ids.graph, graph));
}

/// A playback channel, node 3, on the scene clip with `second` as its other
/// state, and the offset of its current state in the animator state.
fn two_states(ids: SceneIds, second: AssetId) -> (AnimationGraph, usize) {
    let id = AnimationNodeId;
    let clip = |node, asset: AssetId| AnimationNodeDescriptor::Clip {
        id: id(node),
        clip: asset.into(),
        speed_parameter: None,
    };
    let state = |name: &str, node| AnimationStateDescriptor {
        name: name.into(),
        pose: id(node),
        tags: Vec::new(),
    };
    let graph = compile_descriptor(&AnimationGraphDescriptor {
        source_nodes: Vec::new(),
        skeleton_id: ids.skeleton,
        parameters: Vec::new(),
        slots: Vec::new(),
        nodes: vec![
            clip(1, ids.clip),
            clip(2, second),
            AnimationNodeDescriptor::PlaybackChannel {
                id: id(3),
                states: vec![state("first", 1), state("second", 2)],
            },
        ],
        output: id(3),
    })
    .unwrap();
    let offset = graph
        .nodes
        .iter()
        .find_map(|node| match node {
            GraphNode::PlaybackChannel { state_offset, .. } => Some(*state_offset as usize),
            _ => None,
        })
        .unwrap();
    (graph, offset)
}

/// A 1D blend space that samples only the scene clip until its "blend"
/// parameter selects `second`, which then starts from its beginning.
fn blend_space(ids: SceneIds, second: AssetId) -> AnimationGraph {
    let entry = |position, clip: AssetId| AnimationBlendSpace1DEntry {
        position,
        clip: clip.into(),
    };
    compile_descriptor(&AnimationGraphDescriptor {
        source_nodes: Vec::new(),
        skeleton_id: ids.skeleton,
        parameters: vec![AnimationParameterDescriptor {
            id: AnimationParameterId(1),
            name: "blend".into(),
            default_value: AnimationParameterDefault::Float(0.0),
        }],
        slots: Vec::new(),
        nodes: vec![AnimationNodeDescriptor::BlendSpace1D {
            id: AnimationNodeId(1),
            parameter: AnimationParameterId(1),
            entries: vec![entry(0.0, ids.clip), entry(1.0, second)],
        }],
        output: AnimationNodeId(1),
    })
    .unwrap()
}

fn current_state(app: &App, entity: Entity, offset: usize) -> u16 {
    let state = &app
        .world
        .get::<Animator3D>(entity)
        .unwrap()
        .graph_instance
        .state;
    u16::from_le_bytes(state[offset..offset + 2].try_into().unwrap())
}

fn set_budget(app: &mut App, lookahead_seconds: f32, max_prefetch_segments: u32) {
    *app.world.resource_mut::<ClipStreamingBudget>() = ClipStreamingBudget {
        lookahead_seconds,
        max_prefetch_segments,
    };
}

fn streaming_stats(app: &App) -> ClipStreamingStats {
    *app.world.resource::<ClipStreamingStats>()
}

fn segment_handle(app: &App, id: AssetId) -> Option<Handle<ClipSegment>> {
    app.world
        .resource::<AssetServer>()
        .get_handle::<ClipSegment>(id)
}

/// Whether anything besides the asset server holds segment `id`.
fn referenced(app: &App, id: AssetId) -> bool {
    segment_handle(app, id).is_some_and(|handle| handle.ref_count() > 1)
}

/// Segments `entity`'s own stream cache holds: those it sampled and those its
/// cursor travels into.
fn requests(app: &App, entity: Entity) -> usize {
    app.world.resource::<AnimationEvaluationCache>().entries[&entity]
        .clip_sampling
        .streams
        .active_requests()
}

fn waits_for_streaming(logs: &[(tracing::Level, String)]) -> bool {
    logs.iter()
        .any(|(_, message)| message.contains("waits for streaming"))
}

#[test]
fn travel_prefetch_holds_the_next_segment_only_near_the_crossing() {
    let ids = SceneIds::new();
    let (mut app, _) = scene_with(AnimationUpdateMode::Frame, ids);
    let server = app.world.resource_mut::<AssetServer>();
    let baked = segment(server, ids.clip, ids.clip, 0.5);
    serve(server, &baked.segments, None);
    let [first, second] = [&baked.segments[0], &baked.segments[1]];
    for frame in 1..=4 {
        tick(&mut app, 0.1, FrameExecution::UpdateOnly);
        let stats = streaming_stats(&app);
        // A quarter second of travel at this speed first reaches the boundary
        // at 0.5 from the cursor at 0.3.
        if frame < 3 {
            assert_eq!(stats.prefetch_segments, 0, "frame {frame}");
            assert!(segment_handle(&app, second.id).is_none(), "frame {frame}");
            continue;
        }
        assert!(referenced(&app, second.id), "frame {frame}");
        assert_eq!(
            segment_handle(&app, second.id).unwrap().state(),
            HandleState::Loaded
        );
        assert_eq!(
            stats,
            ClipStreamingStats {
                referenced_segments: 2,
                referenced_bytes: (first.bytes.len() + second.bytes.len()) as u64,
                prefetch_segments: 1,
                refused_prefetches: 0,
                loading_segments: 0,
                evicted_segments: 0,
            },
            "frame {frame}"
        );
    }
}

#[test]
fn a_prefetch_waiting_on_its_load_is_ready_on_the_crossing_frame() {
    let ids = SceneIds::new();
    let (mut app, entity) = scene_with(AnimationUpdateMode::Frame, ids);
    let server = app.world.resource_mut::<AssetServer>();
    let baked = segment(server, ids.clip, ids.clip, 0.5);
    load_segment(server, &baked.segments[0], None);
    serve(server, &baked.segments[1..], Some(ids.clip));
    let second = baked.segments[1].id;
    let logs = logged(|| {
        for frame in 1..=4 {
            tick(&mut app, 0.1, FrameExecution::UpdateOnly);
            // Requested from 0.3, the next segment loads in the dependency pass.
            let loading = streaming_stats(&app).loading_segments;
            assert_eq!(loading, u32::from(frame == 3), "frame {frame}");
            app.world.resource::<AssetServer>().process_dependencies();
        }
        close(cursor(&app, entity), 0.4);
        assert_eq!(
            segment_handle(&app, second).map(|handle| handle.state()),
            Some(HandleState::Loaded)
        );
        tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    });
    close(cursor(&app, entity), 0.5);
    let pose = &app
        .world
        .get::<PoseOutput>(entity)
        .unwrap()
        .local_transforms;
    close(pose[0].translation.x, 0.5);
    assert!(!waits_for_streaming(&logs), "{logs:?}");
}

#[test]
fn travel_runs_backward_and_wraps_loops_but_stops_at_once_clip_ends() {
    let ids = SceneIds::new();
    let (mut app, entity) = scene_with(AnimationUpdateMode::Frame, ids);
    let server = app.world.resource_mut::<AssetServer>();
    let baked = segment(server, ids.clip, ids.clip, 0.25);
    serve(server, &baked.segments, None);
    set_budget(&mut app, 0.3, 256);
    tick(&mut app, 1.3, FrameExecution::UpdateOnly);
    assert_eq!(
        requests(&app, entity),
        1,
        "a once clip ends at its last segment"
    );
    app.world
        .get_component_mut::<Animator3D>(entity)
        .unwrap()
        .speed = -1.0;
    tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    close(cursor(&app, entity), 1.2);
    assert_eq!(
        requests(&app, entity),
        1,
        "clip time waits out the overshoot"
    );
    tick(&mut app, 0.3, FrameExecution::UpdateOnly);
    close(cursor(&app, entity), 0.9);
    assert!(referenced(&app, baked.segments[2].id));
    assert_eq!(requests(&app, entity), 2);

    let ids = SceneIds::new();
    let (mut app, entity) = scene_with(AnimationUpdateMode::Frame, ids);
    let server = app.world.resource_mut::<AssetServer>();
    set_loop_mode(server, ids.clip, LoopMode::Loop);
    let baked = segment(server, ids.clip, ids.clip, 0.25);
    serve(server, &baked.segments, None);
    tick(&mut app, 0.9, FrameExecution::UpdateOnly);
    assert!(referenced(&app, baked.segments[0].id));
    assert_eq!(
        requests(&app, entity),
        2,
        "a looping clip wraps to its start"
    );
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
    let server = streaming.world.resource_mut::<AssetServer>();
    let baked = segment(server, ids.clip, next, 0.5);
    serve(server, &baked.segments, Some(ids.clip));
    let server = resident.world.resource_mut::<AssetServer>();
    for pose in &segment(server, ids.clip, next, 0.5).segments {
        load_segment(server, pose, None);
    }
    let start = baked.segments[0].id;
    let mut entered = false;
    for frame in 0..16 {
        let logs = logged(|| {
            for app in [&mut streaming, &mut resident] {
                tick(app, 0.1, FrameExecution::UpdateOnly);
                app.world.resource::<AssetServer>().process_dependencies();
            }
        });
        if frame == 0 {
            follow_first_state(&mut streaming, a, 3, 1, FollowOnOptions::default());
            follow_first_state(&mut resident, b, 3, 1, FollowOnOptions::default());
        }
        let state = current_state(&streaming, a, offset);
        assert_eq!(current_state(&resident, b, offset), state, "frame {frame}");
        assert_eq!(
            visible(&streaming, a),
            visible(&resident, b),
            "frame {frame}"
        );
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
    let layout = graph.parameter_layout.clone();
    let [(mut streaming, a), (mut resident, b)] = [(); 2].map(|()| {
        let (mut app, entity) = scene_with(AnimationUpdateMode::Frame, ids);
        set_graph(&mut app, entity, ids, graph.clone());
        (app, entity)
    });
    let server = streaming.world.resource_mut::<AssetServer>();
    let baked = segment(server, ids.clip, next, 0.5);
    serve(server, &baked.segments, Some(ids.clip));
    let server = resident.world.resource_mut::<AssetServer>();
    for pose in &segment(server, ids.clip, next, 0.5).segments {
        load_segment(server, pose, None);
    }
    for (app, entity) in [(&mut streaming, a), (&mut resident, b)] {
        tick(app, 0.1, FrameExecution::UpdateOnly);
        app.world.resource::<AssetServer>().process_dependencies();
        let animator = app.world.get_component_mut::<Animator3D>(entity).unwrap();
        assert!(animator.set_float(&layout, "blend", 1.0));
    }
    assert!(referenced(&streaming, baked.segments[0].id));
    let logs = logged(|| {
        tick(&mut streaming, 0.1, FrameExecution::UpdateOnly);
        tick(&mut resident, 0.1, FrameExecution::UpdateOnly);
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
    let section = |name: &str, clip: AssetId, next_section: Option<&str>| MontageSection {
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
        curve: BlendCurve::Linear,
    };
    let montage = Montage {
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
    let server = app.world.resource_mut::<AssetServer>();
    let baked = segment(server, ids.clip, next, 0.5);
    serve(server, &baked.segments, None);
    crate::test_assets::load(server, montage_id, &montage);
    let graph = AnimationGraph {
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
    let animator = app.world.get_component_mut::<Animator3D>(entity).unwrap();
    animator.set_graph_handle(loaded_as(ids.graph, graph));
    animator.play_montage(
        &montage,
        montage_id,
        crate::montage::MontagePlayOptions::new(crate::montage::SlotReplacement::BlendOut),
    );
    for frame in 0..5 {
        tick(&mut app, 0.1, FrameExecution::UpdateOnly);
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
        let server = app.world.resource_mut::<AssetServer>();
        let copy = segment(server, ids.clip, next, 0.25);
        let baked = segment(server, ids.clip, ids.clip, 0.25);
        serve(server, baked.segments.iter().chain(&copy.segments), None);
        set_budget(&mut app, 0.6, max);
        // From 0.1 the cursor travels 0.6 s into the second and third
        // segments; the unselected blend entry starts in its first.
        tick(&mut app, 0.1, FrameExecution::UpdateOnly);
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
        let server = app.world.resource_mut::<AssetServer>();
        let copy = segment(server, ids.clip, next, 0.5);
        let baked = segment(server, ids.clip, ids.clip, 0.5);
        serve(
            server,
            baked.segments.iter().chain(&copy.segments),
            Some(ids.clip),
        );
        set_budget(&mut app, 0.25, max);
        (app, entity)
    });
    let mut shown_early = false;
    for frame in 0..20 {
        for (app, entity) in &mut twins {
            tick(app, 0.1, FrameExecution::UpdateOnly);
            app.world.resource::<AssetServer>().process_dependencies();
            if frame == 0 {
                follow_first_state(app, *entity, 3, 1, FollowOnOptions::default());
            }
        }
        let [(on, a), (off, b)] = &mut twins;
        assert_eq!(simulation(on, *a), simulation(off, *b), "frame {frame}");
        assert_eq!(tag_events(on), tag_events(off), "frame {frame}");
        shown_early |= visible(on, *a) != visible(off, *b);
    }
    assert!(
        shown_early,
        "the prefetching twin shows segments the other waits for"
    );
}

#[test]
fn passed_and_reimported_segments_stay_evictable() {
    let ids = SceneIds::new();
    let (mut app, _) = scene_with(AnimationUpdateMode::Frame, ids);
    let server = app.world.resource_mut::<AssetServer>();
    // Held so that eviction cannot remove the clip header itself.
    let header = server.get_handle::<AnimationClip3D>(ids.clip).unwrap();
    let resident = header.get().unwrap();
    let old = resident.segmented(ids.clip, "", 0.25).unwrap();
    let new = resident.segmented(ids.clip, "reimport", 0.25).unwrap();
    serve(server, old.segments.iter().chain(&new.segments), None);
    assert!(header.reload_with(old.clip));
    for _ in 0..6 {
        tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    }
    let passed = old.segments[1].id;
    assert!(!referenced(&app, passed));
    {
        let server = app.world.resource::<AssetServer>();
        server.update_eviction_pool();
        assert_eq!(server.run_eviction(0), vec![passed]);
    }

    assert!(header.reload_with(new.clip));
    tick(&mut app, 0.1, FrameExecution::UpdateOnly);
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
    let server = app.world.resource_mut::<AssetServer>();
    let copy = segment(server, ids.clip, next, 0.5);
    let baked = segment(server, ids.clip, ids.clip, 0.5);
    serve(server, baked.segments.iter().chain(&copy.segments), None);
    let mut animator = app.world.get::<Animator3D>(fixed).unwrap().clone();
    let mut graph = animator
        .graph_instance
        .graph
        .get()
        .unwrap()
        .as_ref()
        .clone();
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
    app.world.insert(
        frame_entity,
        SkinningData {
            matrices: Vec::new(),
        },
    );
    for frame in 1..=6 {
        tick(&mut app, 0.125, FrameExecution::UpdateOnly);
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
