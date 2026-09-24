//! A restore followed by the same inputs replays each tick of the original run:
//! the same snapshot, or the same simulation fields where the pose depends on
//! streaming IO or the view, and the same tag events.

use super::streaming::{simulation, tag_events, visible};
use super::*;
use crate::graph::descriptor::*;
use std::fmt::Debug;

/// What one tick recorded, and the tag events it emitted.
type Frame<T> = (T, Vec<String>);

fn snapshot(app: &App, entity: Entity) -> Vec<u8> {
    AnimationSnapshot::capture(&app.world, entity)
        .unwrap()
        .to_bytes()
        .unwrap()
}

fn run<T>(
    app: &mut App,
    entity: Entity,
    ticks: usize,
    execution: FrameExecution,
    record: &impl Fn(&App, Entity) -> T,
) -> Vec<Frame<T>> {
    (0..ticks)
        .map(|_| {
            tick(app, 0.1, execution);
            (record(app, entity), tag_events(app))
        })
        .collect()
}

/// Checkpoint `entity`, run `ticks` ticks, restore the checkpoint, apply
/// `between`, and run the same ticks again. Each replayed tick must record the
/// same and emit the same tag events. Returns the original run.
fn assert_replays<T: PartialEq + Debug>(
    app: &mut App,
    entity: Entity,
    ticks: usize,
    execution: FrameExecution,
    between: impl FnOnce(&mut App),
    record: impl Fn(&App, Entity) -> T,
) -> Vec<Frame<T>> {
    let mut saved = AnimationSnapshot::from_bytes(&snapshot(app, entity)).unwrap();
    let expected = run(app, entity, ticks, execution, &record);
    saved.restore(&mut app.world).unwrap();
    between(app);
    let replayed = run(app, entity, ticks, execution, &record);
    for (index, (replayed, expected)) in replayed.iter().zip(&expected).enumerate() {
        assert_eq!(replayed, expected, "replayed tick {index}");
    }
    expected
}

/// The scene on the frame clock with its clip split into two half-second pose
/// segments. The second is loaded, or with `pending` stays loading until the
/// next dependency pass.
fn streamed(pending: bool) -> (App, Entity, Handle<ClipSegment>) {
    let ids = SceneIds::new();
    let (mut app, entity) = scene_with(AnimationUpdateMode::Frame, ids);
    let server = app.world.resource_mut::<AssetServer>();
    let clip = server.get_handle::<AnimationClip3D>(ids.clip).unwrap();
    let baked = clip.get().unwrap().segmented(ids.clip, "", 0.5).unwrap();
    assert!(clip.reload_with(baked.clip.clone()));
    load_segment(server, &baked.segments[0], None);
    let second = load_segment(server, &baked.segments[1], pending.then_some(ids.clip));
    (app, entity, second)
}

#[test]
fn tags_and_segment_boundaries_replay_with_streaming_off_and_on() {
    for streaming in [false, true] {
        let (mut app, entity) = if streaming {
            let (app, entity, _) = streamed(false);
            (app, entity)
        } else {
            scene(AnimationUpdateMode::Frame)
        };
        tick(&mut app, 0.1, FrameExecution::UpdateOnly);
        // The cursor runs from 0.1 to 0.9: the tag enters at 0.15, the pose
        // crosses into the second segment at 0.5, and the tag exits at 0.8.
        let frames = assert_replays(
            &mut app,
            entity,
            8,
            FrameExecution::UpdateOnly,
            |_| {},
            snapshot,
        );
        let tags: Vec<&String> = frames.iter().flat_map(|(_, tags)| tags).collect();
        for event in ["Enter", "Exit"] {
            assert!(
                tags.iter().any(|tag| tag.contains(event)),
                "streaming {streaming}: {tags:?}"
            );
        }
    }
}

#[test]
fn a_segment_arriving_before_the_replay_leaves_simulation_unchanged() {
    let (mut app, entity, second) = streamed(true);
    for _ in 0..3 {
        tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    }
    // The original run draws the held pose past 0.5, the replay the loaded one.
    assert_replays(
        &mut app,
        entity,
        5,
        FrameExecution::UpdateOnly,
        |app| {
            app.world.resource::<AssetServer>().process_dependencies();
        },
        simulation,
    );
    assert_eq!(second.state(), HandleState::Loaded);
}

#[test]
fn a_pending_sampler_draws_its_held_pose_after_a_restore() {
    let (mut app, entity, second) = streamed(true);
    for _ in 0..7 {
        tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    }
    let held = visible(&app, entity);
    assert_ne!(held.0, [BoneTransform::IDENTITY]);
    let frames = assert_replays(
        &mut app,
        entity,
        2,
        FrameExecution::UpdateOnly,
        |_| {},
        |app, entity| (visible(app, entity), snapshot(app, entity)),
    );
    for ((shown, _), _) in frames {
        assert_eq!(shown, held);
    }
    assert_eq!(second.state(), HandleState::Loading);
}

/// A frame-clock scene whose graph is a state machine: `go` blends from `a` to
/// `b`, and `stop` interrupts any state or transition into `c`, whose clip
/// has only a `late` tag.
fn machine_scene() -> (App, Entity) {
    let ids = SceneIds::new();
    let (mut app, entity) = scene_with(AnimationUpdateMode::Frame, ids);
    let server = app.world.resource_mut::<AssetServer>();
    let source = server.get_handle::<AnimationClip3D>(ids.clip).unwrap();
    let mut late = source.get().unwrap().as_ref().clone();
    late.tags = vec![AnimationTag {
        name: "late".into(),
        start_time: 0.25,
        end_time: 0.45,
        payload: TagPayload::None,
    }];
    let late_id = AssetId::new();
    crate::test_assets::load(server, late_id, &late);
    let id = AnimationNodeId;
    let flag = |parameter, name: &str| AnimationParameterDescriptor {
        id: AnimationParameterId(parameter),
        name: name.into(),
        default_value: AnimationParameterDefault::Bool(false),
    };
    let clip = |node, clip: AssetId| AnimationNodeDescriptor::Clip {
        id: id(node),
        clip: clip.into(),
        speed_parameter: None,
    };
    let state = |name: &str, node| AnimationStateDescriptor {
        name: name.into(),
        pose: id(node),
        tags: Vec::new(),
    };
    let transition =
        |source, target: &str, parameter, duration, priority| AnimationTransitionDescriptor {
            source,
            target: target.into(),
            condition: AnimationConditionDescriptor::Bool {
                parameter: AnimationParameterId(parameter),
                expected: true,
            },
            duration,
            priority,
            interruptible: true,
        };
    let graph = compile_descriptor(&AnimationGraphDescriptor {
        skeleton_id: ids.skeleton,
        parameters: vec![flag(1, "go"), flag(2, "stop")],
        slots: Vec::new(),
        nodes: vec![
            clip(1, ids.clip),
            clip(2, ids.clip),
            clip(3, late_id),
            AnimationNodeDescriptor::StateMachine {
                id: id(4),
                states: vec![state("a", 1), state("b", 2), state("c", 3)],
                transitions: vec![
                    transition(
                        AnimationTransitionSourceDescriptor::State("a".into()),
                        "b",
                        1,
                        0.5,
                        0,
                    ),
                    transition(AnimationTransitionSourceDescriptor::Any, "c", 2, 0.4, 1),
                ],
            },
        ],
        output: id(4),
    })
    .unwrap();
    app.world
        .get_component_mut::<Animator3D>(entity)
        .unwrap()
        .set_graph_handle(loaded(graph));
    (app, entity)
}

/// Set a flag of the machine scene. The animator takes the graph's parameter
/// layout on its first tick.
fn raise(app: &mut App, entity: Entity, flag: &str) {
    let animator = app.world.get_component_mut::<Animator3D>(entity).unwrap();
    let layout = animator.parameter_layout.clone();
    assert!(animator.set_bool(&layout, flag, true));
}

/// The state the machine blends to, or `u16::MAX` outside a transition.
fn blend_target(app: &App, entity: Entity) -> u16 {
    let animator = app.world.get::<Animator3D>(entity).unwrap();
    let graph = animator.graph_instance.graph.get().unwrap();
    let offset = graph
        .nodes
        .iter()
        .find_map(|node| match node {
            GraphNode::StateMachine { state_offset, .. } => Some(*state_offset as usize + 4),
            _ => None,
        })
        .unwrap();
    u16::from_le_bytes(
        animator.graph_instance.state[offset..offset + 2]
            .try_into()
            .unwrap(),
    )
}

#[test]
fn a_state_machine_replays_from_inside_a_transition_and_an_interruption() {
    for interrupted in [false, true] {
        let (mut app, entity) = machine_scene();
        tick(&mut app, 0.1, FrameExecution::UpdateOnly);
        tick(&mut app, 0.1, FrameExecution::UpdateOnly);
        raise(&mut app, entity, "go");
        tick(&mut app, 0.1, FrameExecution::UpdateOnly);
        assert_eq!(blend_target(&app, entity), 1);
        if interrupted {
            tick(&mut app, 0.1, FrameExecution::UpdateOnly);
            raise(&mut app, entity, "stop");
            tick(&mut app, 0.1, FrameExecution::UpdateOnly);
            assert_eq!(blend_target(&app, entity), 2);
            // The interruption blends from a frozen copy of the pose it cut.
            assert!(
                !app.world
                    .get::<Animator3D>(entity)
                    .unwrap()
                    .graph_instance
                    .runtime
                    .state_machine_transition_poses
                    .is_empty()
            );
        }
        // Both transitions finish inside the window.
        let frames = assert_replays(
            &mut app,
            entity,
            8,
            FrameExecution::UpdateOnly,
            |_| {},
            snapshot,
        );
        assert_eq!(blend_target(&app, entity), u16::MAX);
        let tags: Vec<String> = frames.into_iter().flat_map(|(_, tags)| tags).collect();
        let tag = if interrupted { "late" } else { "active" };
        assert!(
            tags.iter().any(|event| event.contains(tag)),
            "interrupted {interrupted}: {tags:?}"
        );
    }
}

#[test]
fn a_fixed_animator_replays_every_tick_with_any_cadence_table() {
    for intervals in [None, Some(vec![1])] {
        let (mut app, entity) = scene(AnimationUpdateMode::Fixed);
        if let Some(intervals) = intervals {
            app.world
                .resource_mut::<AnimationEvaluationCadence>()
                .frame_intervals = intervals;
        }
        // A frame-clock animator at this level would skip frames.
        let animator = app.world.get_component_mut::<Animator3D>(entity).unwrap();
        animator.root_motion_mode = RootMotionMode::None;
        animator.lod_mode = AnimationLodMode::Manual;
        animator.lod_level = 2;
        tick(&mut app, 0.1, FrameExecution::UpdateOnly);
        let frames = assert_replays(
            &mut app,
            entity,
            8,
            FrameExecution::UpdateOnly,
            |_| {},
            |app, entity| (cursor(app, entity), snapshot(app, entity)),
        );
        for (index, ((cursor, _), _)) in frames.iter().enumerate() {
            close(*cursor, 0.1 * (index + 2) as f32);
        }
        assert!(frames.iter().any(|(_, tags)| !tags.is_empty()));
    }
}

#[cfg(feature = "runtime-render")]
#[test]
fn a_fixed_replay_drawn_at_another_view_level_simulates_the_same() {
    use acacia_render3d::LodIndex;
    let (mut app, entity, _) = super::motion_replay::motion_scene();
    let mesh = app.world.spawn();
    app.world.insert(mesh, Parent(entity));
    app.world.insert(mesh, LodIndex(0));
    tick(&mut app, 0.1, FrameExecution::UpdateAndRender);
    tick(&mut app, 0.1, FrameExecution::UpdateAndRender);
    assert_eq!(app.world.get::<Animator3D>(entity).unwrap().lod_level, 0);
    // The graph state, with the motion-matching selection, cursor and query
    // countdown, and the applied root motion.
    let simulated = |app: &App, entity| {
        let animator = app.world.get::<Animator3D>(entity).unwrap();
        let root = *app.world.get::<LocalTransform3D>(entity).unwrap();
        (animator.graph_instance.state.clone(), root)
    };
    let frames = assert_replays(
        &mut app,
        entity,
        8,
        FrameExecution::UpdateAndRender,
        |app| app.world.insert(mesh, LodIndex(2)),
        simulated,
    );
    assert_eq!(app.world.get::<Animator3D>(entity).unwrap().lod_level, 2);
    assert!(frames.iter().any(|(_, tags)| !tags.is_empty()));
}
