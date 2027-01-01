//! The `Animator3D` calls of declared-access scripts, which name `Animator3D`
//! in `call_read` or `call_write` as a game names it, through the `script`
//! module: each call reaches what the call type claims, and a write from a
//! script that declared `Animator3D` for reading, or a checkpoint from one
//! that names the animator alone, faults the frame.

use acacia_core::engine::ToGlam;
use acacia_core::{Asset, AssetId, AssetRef, Entity};
use acacia_loader::AssetServer;
use acacia_script_host::test_harness::ScriptHarness;
use acacia_script_rs::script::{ScriptCtx, Update, script};
use glam::{Quat, Vec3};

use super::{animator, two_bone_skeleton};
use crate::components::SkeletonRef;
use crate::graph::descriptor::AnimationGraph3DLoader;
use crate::graph::node::AnimationGraph3D;
use crate::root_motion::RootMotionDelta;
use crate::script::Animator3D;
use crate::skeleton::Skeleton3DLoader;
use acacia_animation_core::AnimationCheckpoints;
use acacia_animation_core::GraphInstanceError;
use acacia_animation_core::{AnimationCheckpointError, BoneIndex};

/// A checkpoint queued, the root motion, and the bone count and a bone index.
type AnimatorRead = (
    Result<bool, AnimationCheckpointError>,
    Option<Vec3>,
    Option<Quat>,
    Option<u16>,
    Option<BoneIndex>,
);

/// Reads its node's animator, root motion and skeleton and queues a
/// checkpoint, declaring `Animator3D` for reading.
#[script(access(call_read(Animator3D)))]
#[derive(Clone, Default)]
struct AnimatorReader {
    read: Option<AnimatorRead>,
}

impl Update for AnimatorReader {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let node = cx.entity();
        self.read = Some(read_animator(cx, node));
    }
}

fn read_animator(cx: &ScriptCtx<'_>, node: Entity) -> AnimatorRead {
    (
        Animator3D::capture_checkpoint(cx, node).and_then(|checkpoint| checkpoint.is_ready()),
        Animator3D::delta_position(cx, node).to_glam(),
        Animator3D::delta_rotation(cx, node).to_glam(),
        Animator3D::bone_count(cx, node),
        Animator3D::get_bone_index(cx, node, "hip"),
    )
}

/// Sets its node's animator speed, binds `graph` to it and queues a
/// checkpoint, declaring `Animator3D` writable. `graph` is not a `#[field]`,
/// so a test sets it once the script is attached.
#[script(access(call_write(Animator3D)))]
#[derive(Clone, Default)]
struct GraphBinder {
    graph: AssetRef<AnimationGraph3D>,
    bound: Option<(Result<(), GraphInstanceError>, Result<bool, AnimationCheckpointError>)>,
}

impl Update for GraphBinder {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let node = cx.entity();
        if let Some(animator) = Animator3D::of(cx, node) {
            animator.set_speed(2.0);
        }
        let bound = Animator3D::set_graph_instance(cx, node, self.graph);
        let queued = Animator3D::capture_checkpoint(cx, node).and_then(|checkpoint| checkpoint.is_ready());
        self.bound = Some((bound, queued));
    }
}

/// Sets its node's animator speed, declaring `Animator3D` for reading alone.
#[script(access(call_read(Animator3D)))]
#[derive(Clone, Default)]
struct ReadOnlySpeedWriter;

impl Update for ReadOnlySpeedWriter {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let node = cx.entity();
        if let Some(animator) = Animator3D::of(cx, node) {
            animator.set_speed(2.0);
        }
    }
}

/// Queues a checkpoint, naming the animator but not the `Animator3D` calls.
#[script(access(read(Animator3D)))]
#[derive(Clone, Default)]
struct UndeclaredCheckpointer;

impl Update for UndeclaredCheckpointer {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let node = cx.entity();
        let _ = Animator3D::capture_checkpoint(cx, node);
    }
}

/// A harness whose node carries everything `Animator3D` claims, the root
/// motion moving it along X and its skeleton reached through `server`.
fn scene(server: AssetServer, skeleton: SkeletonRef) -> (ScriptHarness, Entity) {
    let mut harness = ScriptHarness::new();
    harness.insert_resource(server);
    harness.insert_resource(AnimationCheckpoints::new());
    let node = harness.spawn();
    harness.add_component(node, animator());
    harness.add_component(
        node,
        RootMotionDelta {
            translation: Vec3::X,
            rotation: Quat::IDENTITY,
        },
    );
    harness.add_component(node, skeleton);
    #[cfg(feature = "physics")]
    harness.add_component(node, crate::ragdoll::RagdollMapping3D::default());
    #[cfg(feature = "physics")]
    harness.add_component(node, crate::ragdoll::RagdollControl::default());
    (harness, node)
}

/// [`scene`] with a loaded two-bone skeleton.
fn skeleton_scene() -> (ScriptHarness, Entity) {
    let mut server = AssetServer::new();
    server.register_loader(Skeleton3DLoader);
    let skeleton = crate::test_assets::load(&mut server, AssetId::new(), &two_bone_skeleton());
    scene(server, SkeletonRef { skeleton })
}

/// [`scene`] whose server files `graph` as an animation graph.
fn graph_scene(graph: AssetId) -> (ScriptHarness, Entity) {
    let mut server = AssetServer::new();
    server.register_loader(AnimationGraph3DLoader);
    crate::test_assets::add_asset_catalog(
        &mut server,
        &[("project://graph.acaciadata", graph, AnimationGraph3D::TYPE_NAME)],
    );
    let _handle = server.load::<AnimationGraph3D>(graph);
    let skeleton = SkeletonRef {
        skeleton: acacia_loader::Handle::new(AssetId::new()),
    };
    scene(server, skeleton)
}

#[test]
fn a_script_declaring_the_animator_for_reading_reads_it_and_queues_a_checkpoint() {
    let (mut harness, node) = skeleton_scene();
    harness.attach(node, AnimatorReader::default());

    harness.update();

    let read = harness.script::<AnimatorReader, _>(node, |reader, _| reader.read.clone());
    assert_eq!(
        read,
        Some((
            Ok(false),
            Some(Vec3::X),
            Some(Quat::IDENTITY),
            Some(2),
            Some(BoneIndex { value: 1 }),
        ))
    );
}

#[test]
fn a_script_declaring_the_animator_writable_binds_a_graph_and_sets_the_speed() {
    let graph = AssetId::new();
    let (mut harness, node) = graph_scene(graph);
    harness.attach(node, GraphBinder::default());
    harness.script::<GraphBinder, _>(node, |binder, _| binder.graph = AssetRef::new(graph));

    harness.update();

    let bound = harness.script::<GraphBinder, _>(node, |binder, _| binder.bound.clone());
    let animator = harness.ctx(node, |ctx| {
        ctx.get_on::<Animator3D>(node)
            .map(|animator| (animator.speed(), animator.graph_instance()))
    });
    assert_eq!(bound, Some((Ok(()), Ok(false))));
    assert_eq!(animator, Some((2.0, AssetRef::new(graph))));
}

#[test]
#[should_panic(expected = "`acacia_animation3d::ReadOnlySpeedWriter::update` faulted in Update on ")]
fn an_animator_write_from_a_script_declaring_the_animator_for_reading_faults() {
    let (mut harness, node) = skeleton_scene();
    harness.attach(node, ReadOnlySpeedWriter);
    harness.update();
}

#[test]
#[should_panic(expected = "`acacia_animation3d::UndeclaredCheckpointer::update` faulted in Update on ")]
fn a_checkpoint_from_a_script_not_declaring_the_animator_calls_faults() {
    let (mut harness, node) = skeleton_scene();
    harness.attach(node, UndeclaredCheckpointer);
    harness.update();
}

#[cfg(feature = "physics")]
mod ragdoll {
    use acacia_script_rs::script::{ScriptCtx, Update, script};

    use super::skeleton_scene;
    use crate::script::Animator3D;
    use acacia_animation_core::AnimationUpdateMode;
    use acacia_animation_core::{RagdollPhase, RagdollState, RagdollTransitionError};

    /// Enters its node's ragdoll and reads the state it is in, declaring
    /// `Animator3D` writable.
    #[script(access(call_write(Animator3D)))]
    #[derive(Clone, Default)]
    struct RagdollEnterer {
        entered: Option<(Result<(), RagdollTransitionError>, Option<RagdollState>)>,
    }

    impl Update for RagdollEnterer {
        fn update(&mut self, cx: &mut ScriptCtx) {
            let node = cx.entity();
            let entered = Animator3D::enter_ragdoll(cx, node, 0.5);
            self.entered = Some((entered, Animator3D::get_ragdoll_state(cx, node)));
        }
    }

    /// Enters its node's ragdoll, declaring `Animator3D` for reading alone.
    #[script(access(call_read(Animator3D)))]
    #[derive(Clone, Default)]
    struct ReadOnlyRagdollEnterer;

    impl Update for ReadOnlyRagdollEnterer {
        fn update(&mut self, cx: &mut ScriptCtx) {
            let node = cx.entity();
            let _ = Animator3D::enter_ragdoll(cx, node, 0.5);
        }
    }

    /// [`skeleton_scene`] with an animator on the fixed tick, as a ragdoll
    /// needs.
    fn ragdoll_scene() -> (acacia_script_host::test_harness::ScriptHarness, acacia_core::Entity) {
        let (mut harness, node) = skeleton_scene();
        harness.ctx(node, |ctx| {
            ctx.get_on_mut::<Animator3D>(node)
                .expect("the scene has an animator")
                .set_update_mode(AnimationUpdateMode::Fixed);
        });
        (harness, node)
    }

    #[test]
    fn a_script_declaring_the_animator_writable_enters_the_ragdoll() {
        let (mut harness, node) = ragdoll_scene();
        harness.attach(node, RagdollEnterer::default());

        harness.update();

        let entered = harness.script::<RagdollEnterer, _>(node, |enterer, _| enterer.entered);
        assert_eq!(
            entered,
            Some((
                Ok(()),
                Some(RagdollState {
                    phase: RagdollPhase::Entering,
                    weight: 0.0,
                    owns_root_motion: false,
                })
            ))
        );
    }

    #[test]
    #[should_panic(expected = "`acacia_animation3d::ReadOnlyRagdollEnterer::update` faulted in Update on ")]
    fn a_ragdoll_entry_from_a_script_declaring_the_animator_for_reading_faults() {
        let (mut harness, node) = ragdoll_scene();
        harness.attach(node, ReadOnlyRagdollEnterer);
        harness.update();
    }
}
