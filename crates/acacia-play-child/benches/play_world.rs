//! Instruction counts for the running world a play child sends the editor
//! after each frame it shows: reading the nodes out of the world and finding
//! what changed since the editor's revision. The frame cases count one frame
//! of the same game, for the share the answer has of it.

use acacia_benchmark_support::{Instructions, criterion_case, criterion_parameterized_cases};
use acacia_core::Entity;
use acacia_ecs::{RenderLayers, Transform3D};
use acacia_editor_play::{
    PlayModeBackend, PlaySessionStart, PlayWorldDiff, PlayWorldMirror, PlayWorldQuery, PlayWorldView,
};
use acacia_editor_runtime::test_support::{TestProjectDir, write_test_manifest};
use acacia_editor_runtime::{ControlledClock, RuntimePlayBackend};
use acacia_node::{NODE_FILE_FORMAT, NodeData, NodeFile, NodeHeader, NodeSettings, TransformData3D};
use criterion::Criterion;
use uuid::Uuid;

#[path = "../../acacia-render-integration/benches/support/counted.rs"]
#[expect(dead_code, reason = "a frame here is a step of the play backend, not of an app")]
mod counted;

use counted::count;

/// How many nodes are the children of each node.
const FAN_OUT: usize = 4;

fn node_id(index: usize) -> Uuid {
    Uuid::from_u128(0x1000 + index as u128)
}

/// A tree of `count` 3D nodes.
fn world(count: usize) -> NodeFile {
    NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(1),
            name: "World".to_owned(),
            format_version: NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: (0..count)
            .map(|index| {
                let mut node = NodeData::general(node_id(index), format!("Node {index}"));
                node.dimension = Some("3d".into());
                node.transform_3d = Some(TransformData3D::default());
                if index > 0 {
                    node.parent = Some(node_id((index - 1) / FAN_OUT));
                    node.order = ((index - 1) % FAN_OUT * 10) as i32;
                }
                node
            })
            .collect(),
    }
}

/// A game in Play whose editor holds the world as it stands.
struct Play {
    backend: RuntimePlayBackend,
    nodes: Vec<Entity>,
    mirror: PlayWorldMirror,
    _project: TestProjectDir,
}

impl Play {
    fn start(count: usize) -> Self {
        let project = TestProjectDir::new();
        write_test_manifest(project.path(), &[], "");
        let mut backend = RuntimePlayBackend::new(&[]);
        backend
            .set_controlled_clock(ControlledClock {
                frame_delta: 1.0 / 60.0,
                fixed_delta: None,
            })
            .expect("no game runs yet");
        backend
            .enter(PlaySessionStart::new(&world(count), project.path()))
            .expect("the game starts");
        let live = backend.session_world_mut().expect("the game runs");
        let nodes: Vec<_> = (0..count)
            .map(|index| live.lookup_by_id(node_id(index)).expect("the node is loaded"))
            .collect();
        for &node in &nodes {
            live.add_component(node, RenderLayers::default());
        }
        backend.step(2).expect("the game settles");
        let mut play = Self {
            backend,
            nodes,
            mirror: PlayWorldMirror::default(),
            _project: project,
        };
        let whole = play.ask();
        assert!(
            whole.reset && whole.nodes.len() == count,
            "the first answer is the whole world"
        );
        play.mirror.apply(whole);
        play
    }

    /// What changed since the revision the editor holds, one node of the
    /// world selected.
    fn ask(&mut self) -> PlayWorldDiff {
        let query = PlayWorldQuery {
            since: self.mirror.revision(),
            view: PlayWorldView {
                inspect: Some(node_id(0)),
                ui_canvases: false,
            },
        };
        self.backend.snapshot_since(query).expect("the game answers")
    }

    /// The game with its last `moved` nodes at another place.
    fn with_moved(mut self, moved: usize) -> Self {
        let live = self.backend.session_world_mut().expect("the game runs");
        for &node in self.nodes.iter().rev().take(moved) {
            let mut transform = live.get_component_mut::<Transform3D>(node).expect("a 3D node");
            let mut position = transform.local_position();
            position.x += 1.0;
            transform.set_local_position(position);
        }
        self
    }
}

fn suite(c: &mut Criterion<Instructions>) {
    let mut group = c.benchmark_group("play_world");
    criterion_parameterized_cases!(
        group,
        [
            ("play-world.diff.unchanged.1000-nodes", (1_000, 0)),
            ("play-world.diff.one-moved.1000-nodes", (1_000, 1)),
            ("play-world.diff.all-moved.1000-nodes", (1_000, 1_000)),
            ("play-world.diff.unchanged.10000-nodes", (10_000, 0)),
            ("play-world.diff.one-moved.10000-nodes", (10_000, 1)),
            ("play-world.diff.all-moved.10000-nodes", (10_000, 10_000)),
        ],
        |b, &(nodes, moved)| count(
            b,
            || Play::start(nodes).with_moved(moved),
            Play::ask,
            |_, diff| {
                assert!(!diff.reset && diff.removed.is_empty());
                assert_eq!(diff.nodes.len(), moved, "only the moved nodes travel");
            },
        )
    );
    criterion_case!(group, "play-world.frame.1000-nodes", |b| count(
        b,
        || Play::start(1_000),
        |play| play.backend.step(1).expect("the frame runs"),
        |_, _| {},
    ));
    criterion_case!(group, "play-world.frame.10000-nodes", |b| count(
        b,
        || Play::start(10_000),
        |play| play.backend.step(1).expect("the frame runs"),
        |_, _| {},
    ));
    group.finish();
}

acacia_benchmark_support::instruction_group!(benches, suite);

fn main() {
    counted::use_one_worker();
    acacia_editor_protocol::install_editor_registry(acacia_editor_protocol::EditorRegistry::default());
    benches();
}
