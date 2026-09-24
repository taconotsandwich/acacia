use super::*;
use crate::clip_source::ClipStreamingStats;
use crate::graph::descriptor::*;
use acacia_loader::MemoryProvider;
use std::cell::RefCell;
use std::sync::Once;

/// A frame-clock scene whose clip streams its pose in two half-second
/// segments, driven by `graph` instead of a single clip sampler when given.
/// The first segment is loaded. The second is loaded too, or with `pending`
/// stays loading until the next dependency pass.
fn streamed(
    ids: SceneIds,
    graph: Option<AnimationGraph>,
    pending: bool,
) -> (App, Entity, Handle<ClipSegment>) {
    let (mut app, entity) = scene_with(AnimationUpdateMode::Frame, ids);
    if let Some(graph) = graph {
        app.world
            .get_component_mut::<Animator3D>(entity)
            .unwrap()
            .set_graph_handle(loaded_as(ids.graph, graph));
    }
    let server = app.world.resource_mut::<AssetServer>();
    let clip = server.get_handle::<AnimationClip3D>(ids.clip).unwrap();
    let baked = clip.get().unwrap().segmented(ids.clip, "", 0.5).unwrap();
    assert!(clip.reload_with(baked.clip.clone()));
    load_segment(server, &baked.segments[0], None);
    let second = load_segment(server, &baked.segments[1], pending.then_some(ids.clip));
    (app, entity, second)
}

/// What simulation reads from an animator: its root transform, and all the
/// state it captures except the output poses kept for procedural nodes and
/// transitions, which follow the visible pose.
pub(super) fn simulation(app: &App, entity: Entity) -> (Vec3, Quat, Vec<u8>) {
    let root = *app.world.get::<LocalTransform3D>(entity).unwrap();
    let mut animator = app.world.get::<Animator3D>(entity).unwrap().clone();
    let runtime = &mut animator.graph_instance.runtime;
    runtime.previous_output_pose = None;
    runtime.previous_previous_output_pose = None;
    runtime.state_machine_transition_poses.clear();
    let state = animator.capture_state().unwrap().to_bytes().unwrap();
    (root.position, root.rotation, state)
}

pub(super) fn visible(app: &App, entity: Entity) -> (Vec<BoneTransform>, Vec<(String, f32)>) {
    (
        app.world
            .get::<PoseOutput>(entity)
            .unwrap()
            .local_transforms
            .clone(),
        app.world
            .get::<MorphWeights>(entity)
            .unwrap()
            .weights
            .clone(),
    )
}

pub(super) fn tag_events(app: &mut App) -> Vec<String> {
    app.world.swap_events();
    app.world
        .read_events::<AnimationTagEvent>()
        .unwrap()
        .iter()
        .map(|event| format!("{event:?}"))
        .collect()
}

thread_local! {
    static CAPTURED: RefCell<Option<Vec<(tracing::Level, String)>>> = const { RefCell::new(None) };
}

/// The level and message of each event emitted on this thread while `run` runs.
pub(super) fn logged(run: impl FnOnce()) -> Vec<(tracing::Level, String)> {
    // Global rather than scoped: tracing caches whether a callsite is enabled
    // from the thread that reaches it first, and tests running on other
    // threads reach the same callsites without a subscriber.
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| tracing::subscriber::set_global_default(Logs).unwrap());
    CAPTURED.set(Some(Vec::new()));
    run();
    CAPTURED.take().unwrap()
}

struct Logs;

impl tracing::Subscriber for Logs {
    fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}

    fn event(&self, event: &tracing::Event<'_>) {
        struct Message(String);
        impl tracing::field::Visit for Message {
            fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                if field.name() == "message" {
                    self.0 = format!("{value:?}");
                }
            }
        }
        CAPTURED.with_borrow_mut(|captured| {
            if let Some(captured) = captured {
                let mut message = Message(String::new());
                event.record(&mut message);
                captured.push((*event.metadata().level(), message.0));
            }
        });
    }

    fn enter(&self, _: &tracing::span::Id) {}

    fn exit(&self, _: &tracing::span::Id) {}
}

#[test]
fn pending_pose_segment_changes_only_the_visible_pose_and_morphs() {
    let ids = SceneIds::new();
    let (mut resident, a, _) = streamed(ids, None, false);
    let (mut waiting, b, second) = streamed(ids, None, true);
    let mut held = None;
    let mut pending_frames = 0;
    let mut pending_tags = 0;
    let logs = logged(|| {
        for frame in 0..9 {
            tick(&mut resident, 0.1, FrameExecution::UpdateOnly);
            tick(&mut waiting, 0.1, FrameExecution::UpdateOnly);
            assert_eq!(
                simulation(&waiting, b),
                simulation(&resident, a),
                "frame {frame}"
            );
            let tags = tag_events(&mut resident);
            assert_eq!(tag_events(&mut waiting), tags, "frame {frame}");
            let (shown, live) = (visible(&waiting, b), visible(&resident, a));
            if cursor(&resident, a) < 0.5 {
                assert_eq!(shown, live, "frame {frame}");
                held = Some(shown);
            } else {
                assert_eq!(Some(&shown), held.as_ref(), "frame {frame}");
                assert_ne!(shown.0, live.0, "frame {frame}");
                assert_ne!(shown.1, live.1, "frame {frame}");
                pending_frames += 1;
                pending_tags += tags.len();
            }
        }
    });
    assert!(pending_frames >= 4, "{pending_frames}");
    assert!(pending_tags > 0, "a tag ends while the pose streams");
    assert_eq!(second.state(), HandleState::Loading);
    let waits: Vec<_> = logs
        .iter()
        .filter(|(_, message)| message.contains("waits for streaming"))
        .collect();
    assert_eq!(waits.len(), 1, "{logs:?}");
    assert_eq!(waits[0].0, tracing::Level::DEBUG);
    assert!(
        waits[0].1.contains(&second.id().to_string()),
        "{}",
        waits[0].1
    );
    assert!(
        logs.iter()
            .all(|(level, _)| *level != tracing::Level::ERROR),
        "{logs:?}"
    );

    waiting
        .world
        .resource::<AssetServer>()
        .process_dependencies();
    assert_eq!(second.state(), HandleState::Loaded);
    tick(&mut resident, 0.1, FrameExecution::UpdateOnly);
    tick(&mut waiting, 0.1, FrameExecution::UpdateOnly);
    assert_eq!(simulation(&waiting, b), simulation(&resident, a));
    assert_eq!(visible(&waiting, b), visible(&resident, a));
}

#[test]
fn once_clip_ends_its_state_on_the_same_frame_while_its_pose_streams() {
    let ids = SceneIds::new();
    let id = AnimationNodeId;
    let graph = compile_descriptor(&AnimationGraphDescriptor {
        skeleton_id: ids.skeleton,
        parameters: Vec::new(),
        slots: Vec::new(),
        nodes: vec![
            AnimationNodeDescriptor::Clip {
                id: id(1),
                clip: ids.clip.into(),
                speed_parameter: None,
            },
            AnimationNodeDescriptor::RestPose { id: id(2) },
            AnimationNodeDescriptor::StateMachine {
                id: id(3),
                states: vec![
                    AnimationStateDescriptor {
                        name: "play".into(),
                        pose: id(1),
                        tags: Vec::new(),
                    },
                    AnimationStateDescriptor {
                        name: "done".into(),
                        pose: id(2),
                        tags: Vec::new(),
                    },
                ],
                transitions: vec![AnimationTransitionDescriptor {
                    source: AnimationTransitionSourceDescriptor::State("play".into()),
                    target: "done".into(),
                    condition: AnimationConditionDescriptor::ClipEnded,
                    duration: 0.0,
                    priority: 0,
                    interruptible: true,
                }],
            },
        ],
        output: id(3),
    })
    .unwrap();
    let offset = graph
        .nodes
        .iter()
        .find_map(|node| match node {
            GraphNode::StateMachine { state_offset, .. } => Some(*state_offset as usize),
            _ => None,
        })
        .unwrap();
    let (mut resident, a, _) = streamed(ids, Some(graph.clone()), false);
    let (mut waiting, b, second) = streamed(ids, Some(graph), true);
    let current = |app: &App, entity| {
        let animator = app.world.get::<Animator3D>(entity).unwrap();
        let state = &animator.graph_instance.state[offset..offset + 2];
        u16::from_le_bytes(state.try_into().unwrap())
    };
    let mut ended = None;
    for frame in 0..15 {
        tick(&mut resident, 0.1, FrameExecution::UpdateOnly);
        tick(&mut waiting, 0.1, FrameExecution::UpdateOnly);
        assert_eq!(
            simulation(&waiting, b),
            simulation(&resident, a),
            "frame {frame}"
        );
        if current(&waiting, b) == 1 {
            ended.get_or_insert(frame);
        }
    }
    // The one-second clip ends after ten frames, five of them past the loaded
    // segment.
    assert!(ended.is_some_and(|frame| frame >= 9), "{ended:?}");
    assert_eq!(second.state(), HandleState::Loading);
}

/// Serve `segments` from memory, cataloged at their size so that eviction
/// weighs them. Once per app: the first memory provider answers for every
/// group.
fn serve_sized(server: &mut AssetServer, segments: &[BakedClipSegment]) {
    let mut catalog =
        String::from("schema = 1\n[[groups]]\nid = 1\nfile = 'group.bin'\ncompression = 'none'\n");
    let mut provider = MemoryProvider::new();
    let mut offset = 0;
    for segment in segments {
        let size = segment.bytes.len();
        catalog.push_str(&format!(
            "[[entries]]\nasset_id = '{id}'\ntype_name = '{}'\ncontent_group = 1\n\
            offset = {offset}\ncompressed_size = {size}\nuncompressed_size = {size}\n\
            keys = ['project://assets/{id}.acaciadata']\n",
            ClipSegment::TYPE_NAME,
            id = segment.id,
        ));
        provider.insert(segment.id, segment.bytes.clone());
        offset += size;
    }
    server.add_catalog(TomlCatalog::from_toml(&catalog).unwrap());
    server.add_provider(provider);
}

#[test]
fn evicted_segments_are_counted_once_and_kept_by_every_census() {
    let ids = SceneIds::new();
    let (mut app, _) = scene_with(AnimationUpdateMode::Frame, ids);
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    let server = app.world.resource_mut::<AssetServer>();
    // Held so that eviction cannot remove the clip header itself.
    let header = server.get_handle::<AnimationClip3D>(ids.clip).unwrap();
    let baked = header.get().unwrap().segmented(ids.clip, "", 0.25).unwrap();
    serve_sized(server, &baked.segments);
    assert!(header.reload_with(baked.clip));
    let evicted = |app: &App| app.world.resource::<ClipStreamingStats>().evicted_segments;
    for _ in 0..6 {
        tick(&mut app, 0.1, FrameExecution::UpdateOnly);
        assert_eq!(evicted(&app), 0);
    }
    {
        let server = app.world.resource::<AssetServer>();
        server.update_eviction_pool();
        assert_eq!(server.run_eviction(0), vec![baked.segments[1].id]);
    }
    // The loader sends the unload on the next tick, which the count reads on
    // the tick after; every census since keeps it.
    for _ in 0..4 {
        tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    }
    assert_eq!(evicted(&app), 1);

    // An unload names no asset type: the catalog tells a segment's apart.
    assert_eq!(
        app.world
            .resource::<AssetServer>()
            .type_name_for_id(ids.clip)
            .as_deref(),
        Some(AnimationClip3D::TYPE_NAME)
    );
    for event in [
        AssetEvent::Unloaded { id: ids.clip },
        AssetEvent::Unloaded { id: AssetId::new() },
        AssetEvent::Removed {
            id: baked.segments[2].id,
        },
        AssetEvent::Unloaded {
            id: baked.segments[3].id,
        },
    ] {
        app.world.send_event(event);
    }
    for _ in 0..3 {
        tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    }
    assert_eq!(evicted(&app), 2);
}
