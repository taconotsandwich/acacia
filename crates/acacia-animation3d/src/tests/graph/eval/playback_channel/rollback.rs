use super::*;
use crate::components::{Animator3D, AnimatorState, PoseOutput};
use crate::skinning::SkinningData;
use crate::systems::evaluation::{AnimationEvalOptions, AnimationEvalTargets, evaluate_single_entity_with_outputs};
use acacia_animation_core::StateTarget;
use acacia_core::engine::EntityBits;
use acacia_core::playback::{PlaybackContribution, PlaybackResult, PlaybackStatus, PlaybackStop};
use acacia_loader::Handle;

const CHANNEL: u32 = 4;
const A: u16 = 0;
const B: u16 = 1;
const C: u16 = 2;

struct Controller {
    skeleton: Skeleton3D,
    server: AssetServer,
    graph: Arc<AnimationGraph3D>,
    animator: Animator3D,
}

impl Controller {
    /// Channel [`CHANNEL`] over three clips at heights 1, 2 and 3.
    fn new(duration: [f32; 3], loop_mode: [LoopMode; 3]) -> (Self, [AssetId; 3]) {
        let mut server = clip_server();
        let clips = [0, 1, 2].map(|index| {
            let height = (index + 1) as f32;
            let (duration, mode) = (duration[index], loop_mode[index]);
            ramp(&mut server, AssetId::NIL, duration, mode, height)
        });
        let graph = compile(
            Vec::new(),
            vec![
                clip(1, clips[0]),
                clip(2, clips[1]),
                clip(3, clips[2]),
                channel(CHANNEL, vec![state("a", 1), state("b", 2), state("c", 3)]),
            ],
            CHANNEL,
        );
        let handle = Handle::new(AssetId::new());
        acacia_loader::engine::handle_set_loading(&handle);
        assert!(acacia_loader::engine::handle_set_loaded(&handle, graph));
        let graph = handle.get().unwrap();
        let controller = Self {
            skeleton: make_skeleton(1),
            server,
            animator: Animator3D::from_graph_handle(handle),
            graph,
        };
        (controller, clips)
    }

    /// The pose shown and the controller state after one step.
    fn advance(&mut self) -> (Vec<BoneTransform>, Vec<u8>) {
        let mut pose = PoseOutput::new(1);
        let mut skinning = SkinningData {
            matrices: vec![Mat4::IDENTITY],
        };
        evaluate_single_entity_with_outputs(
            &self.skeleton,
            &self.graph,
            &mut self.animator,
            AnimationEvalTargets {
                pose_output: &mut pose,
                skinning: &mut skinning,
                root_motion: None,
                morph_weights: None,
            },
            AnimationEvalOptions {
                dt: DT,
                asset_server: Some(&self.server),
            },
            Entity::new(1, 1),
        );
        let state = self.animator.capture_state().unwrap().to_bytes().unwrap();
        (pose.local_transforms, state)
    }

    fn advances(&mut self, count: usize) {
        for _ in 0..count {
            self.advance();
        }
    }

    fn play(&mut self, state: u16, fade: f32) -> PlaybackHandle {
        self.animator.play_state_target(
            StateTarget {
                channel: CHANNEL,
                state,
            },
            PlayStateOptions {
                fade,
                ..PlayStateOptions::default()
            },
        )
    }

    fn then(&mut self, predecessor: PlaybackHandle, state: u16, options: FollowOnOptions) -> PlaybackHandle {
        self.animator.then_state(
            predecessor,
            StateTarget {
                channel: CHANNEL,
                state,
            },
            options,
        )
    }

    fn checkpoint(&self) -> AnimatorState {
        let bytes = self.animator.capture_state().unwrap().to_bytes().unwrap();
        AnimatorState::from_bytes(&bytes).unwrap()
    }

    /// Two steps into the transition, then an interruption played out.
    fn script(&mut self) -> Vec<(Vec<BoneTransform>, Vec<u8>)> {
        let mut frames: Vec<_> = (0..2).map(|_| self.advance()).collect();
        self.play(C, 0.5);
        frames.extend((0..6).map(|_| self.advance()));
        frames
    }

    /// `count` updates and what each said about `followed`.
    fn updates(&mut self, followed: [PlaybackHandle; 2], count: usize) -> Vec<Update> {
        (0..count)
            .map(|_| {
                let (pose, state) = self.advance();
                let status = followed.map(|handle| self.animator.query_playback(handle));
                Update { pose, state, status }
            })
            .collect()
    }
}

#[test]
fn a_checkpoint_taken_mid_transition_replays_the_restarted_states() {
    let (mut controller, [_, b, _]) = Controller::new([4.0; 3], [LoopMode::Loop; 3]);
    let b_cursor = cursor_offset(&controller.graph, b);
    controller.advances(3);
    controller.play(B, 1.0);
    controller.advances(4);
    // `b` restarted when the transition began four steps ago.
    close(read_f32(&controller.animator.graph_instance.state, b_cursor), 4.0 * DT);
    let checkpoint = controller.checkpoint();

    let expected = controller.script();
    controller.play(A, 0.0);
    controller.advance();
    controller.animator.restore_state(&checkpoint).unwrap();
    assert_eq!(controller.script(), expected);
}

/// What one update showed, held and said about the playbacks it follows.
#[derive(Debug, PartialEq)]
struct Update {
    pose: Vec<BoneTransform>,
    state: Vec<u8>,
    status: [PlaybackStatus; 2],
}

impl Update {
    fn height(&self) -> f32 {
        self.pose[0].translation.y
    }
}

/// `b` plays half a second once on a four-step clock, and `c` loops.
fn following() -> Controller {
    Controller::new([4.0, 0.5, 4.0], [LoopMode::Loop, LoopMode::Once, LoopMode::Loop]).0
}

/// Runs `count` updates, leaves for another state, returns to `checkpoint` and
/// asserts that the same updates come out. Returns them.
fn assert_replays(
    controller: &mut Controller,
    followed: [PlaybackHandle; 2],
    checkpoint: &AnimatorState,
    count: usize,
) -> Vec<Update> {
    let expected = controller.updates(followed, count);
    controller.play(A, 0.5);
    controller.advances(2);
    controller.animator.restore_state(checkpoint).unwrap();
    assert_eq!(controller.updates(followed, count), expected);
    expected
}

#[test]
fn a_checkpoint_with_a_then_still_queued_replays_its_start() {
    let mut controller = following();
    controller.advance();
    let b = controller.play(B, 0.0);
    let c = controller.then(b, C, FollowOnOptions::default());
    let checkpoint = controller.checkpoint();

    let updates = assert_replays(&mut controller, [b, c], &checkpoint, 8);
    close(updates[2].height(), 2.0);
    assert_eq!(updates[2].status[0].result, PlaybackResult::Active);
    assert_eq!(updates[2].status[1].contribution, PlaybackContribution::None);
    // `b`'s fourth step ends it, and that same update starts `c`.
    close(updates[3].height(), 3.0);
    assert_eq!(updates[3].status[0].result, PlaybackResult::Completed);
    assert_eq!(updates[3].status[1].result, PlaybackResult::Active);
    assert_eq!(updates[3].status[1].contribution, PlaybackContribution::Active);
}

#[test]
fn a_checkpoint_on_the_update_before_a_clip_ends_replays_the_then_it_starts() {
    let mut controller = following();
    let b = controller.play(B, 0.0);
    let c = controller.then(b, C, FollowOnOptions::default());
    controller.advances(3);
    let checkpoint = controller.checkpoint();
    assert_eq!(controller.animator.query_playback(b).result, PlaybackResult::Active);

    let updates = assert_replays(&mut controller, [b, c], &checkpoint, 6);
    assert_eq!(updates[0].status[0].result, PlaybackResult::Completed);
    close(updates[0].height(), 3.0);
    close(updates[0].pose[0].translation.x, DT);
}

#[test]
fn a_checkpoint_inside_an_early_fade_replays_the_rest_of_it() {
    let mut controller = following();
    let b = controller.play(B, 0.0);
    let c = controller.then(
        b,
        C,
        FollowOnOptions {
            fade: 0.5,
            early_fade: 0.25,
            ..FollowOnOptions::default()
        },
    );
    // A quarter second left of `b` starts the fade on the second step.
    controller.advances(3);
    let checkpoint = controller.checkpoint();
    let status = controller.animator.query_playback(b);
    assert_eq!(status.result, PlaybackResult::Completed);
    assert_eq!(status.contribution, PlaybackContribution::Outgoing);

    let updates = assert_replays(&mut controller, [b, c], &checkpoint, 5);
    assert!(updates[0].height() < 3.0, "still fading");
    assert_eq!(updates[0].status[0].contribution, PlaybackContribution::Outgoing);
    close(updates[2].height(), 3.0);
    assert_eq!(updates[2].status[0].contribution, PlaybackContribution::None);
}

#[test]
fn a_checkpoint_replays_a_play_that_cancels_a_waiting_then() {
    let mut controller = following();
    let b = controller.play(B, 0.0);
    let c = controller.then(b, C, FollowOnOptions::default());
    controller.advance();
    let checkpoint = controller.checkpoint();

    let run = |controller: &mut Controller| {
        let a = controller.play(A, 0.0);
        let updates = controller.updates([b, c], 6);
        (a, updates)
    };
    let expected = run(&mut controller);
    assert_eq!(expected.1[0].status[1].result, PlaybackResult::Cancelled);
    close(expected.1[5].height(), 1.0);
    controller.animator.restore_state(&checkpoint).unwrap();
    assert_eq!(run(&mut controller), expected);
}

#[test]
fn a_checkpoint_holding_every_request_a_channel_can_queue_replays_them() {
    let mut controller = following();
    let b = controller.play(B, 0.0);
    let mut playing = vec![b];
    for state in [C, A, C, A] {
        let last = *playing.last().unwrap();
        playing.push(controller.then(last, state, FollowOnOptions::default()));
    }
    controller.advance();
    // A stop for each follow-on and the state they follow, then a play and four
    // follow-ons of its own: everything one channel takes before an update.
    for handle in playing.iter().rev() {
        controller.animator.stop_playback(*handle, PlaybackStop::Immediate);
    }
    let a = controller.play(A, 0.0);
    let mut queued = vec![a];
    for state in [B, C, B, C] {
        let last = *queued.last().unwrap();
        queued.push(controller.then(last, state, FollowOnOptions::default()));
    }
    for handle in playing.iter().chain(&queued) {
        assert_ne!(
            controller.animator.query_playback(*handle).result,
            PlaybackResult::Rejected
        );
    }
    let checkpoint = controller.checkpoint();

    let updates = assert_replays(&mut controller, [b, a], &checkpoint, 2);
    assert_eq!(updates[0].status[0].result, PlaybackResult::Cancelled);
    assert_eq!(updates[0].status[1].result, PlaybackResult::Active);
    close(updates[0].height(), 1.0);
}
