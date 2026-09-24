use super::*;
use crate::components::{Animator3D, AnimatorState, PoseOutput};
use crate::skinning::SkinningData;
use crate::systems::{
    AnimationEvalOptions, AnimationEvalTargets, evaluate_single_entity_with_outputs,
};
use acacia_loader::Handle;

struct Controller {
    skeleton: Skeleton,
    server: AssetServer,
    graph: Arc<AnimationGraph>,
    animator: Animator3D,
}

impl Controller {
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

    fn set(&mut self, name: &str, value: bool) {
        assert!(
            self.animator
                .parameters
                .set_bool(&self.graph.parameter_layout, name, value)
        );
    }

    /// Two steps into the transition, then an interruption played out.
    fn script(&mut self) -> Vec<(Vec<BoneTransform>, Vec<u8>)> {
        let mut frames: Vec<_> = (0..2).map(|_| self.advance()).collect();
        self.set("jump", true);
        frames.extend((0..6).map(|_| self.advance()));
        frames
    }
}

#[test]
fn a_checkpoint_taken_mid_transition_replays_the_restarted_states() {
    let mut server = clip_server();
    let [a, b, c] =
        [1.0, 2.0, 3.0].map(|height| ramp(&mut server, AssetId::NIL, 4.0, LoopMode::Loop, height));
    let graph = compile(
        bools(&["go", "jump"]),
        vec![
            clip(1, a),
            clip(2, b),
            clip(3, c),
            machine(
                4,
                vec![state("a", 1), state("b", 2), state("c", 3)],
                vec![
                    AnimationTransitionDescriptor {
                        interruptible: true,
                        ..when(Some("a"), "b", 1, true, 1.0)
                    },
                    AnimationTransitionDescriptor {
                        priority: 1,
                        interruptible: true,
                        ..when(None, "c", 2, true, 0.5)
                    },
                ],
            ),
        ],
        4,
    );
    let b_cursor = cursor_offset(&graph, b);
    let handle = Handle::new(AssetId::new());
    handle.set_loading();
    assert!(handle.set_loaded(graph));
    let graph = handle.get().unwrap();
    let mut controller = Controller {
        skeleton: make_skeleton(1),
        server,
        animator: Animator3D::from_graph_handle(handle),
        graph,
    };
    for _ in 0..3 {
        controller.advance();
    }
    controller.set("go", true);
    for _ in 0..4 {
        controller.advance();
    }
    // `b` restarted when the transition began four steps ago.
    close(
        read_f32(&controller.animator.graph_instance.state, b_cursor),
        4.0 * DT,
    );
    let bytes = controller
        .animator
        .capture_state()
        .unwrap()
        .to_bytes()
        .unwrap();
    let checkpoint = AnimatorState::from_bytes(&bytes).unwrap();

    let expected = controller.script();
    controller.set("go", false);
    controller.advance();
    controller.animator.restore_state(&checkpoint).unwrap();
    assert_eq!(controller.script(), expected);
}
