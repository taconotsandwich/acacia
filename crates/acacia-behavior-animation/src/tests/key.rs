//! What a brain's playback key holds, read by a task of the test's own.

use acacia_behavior::LayerStatus;
use acacia_behavior::engine::{NativeTask, NativeTaskContext, NativeTaskSet, NativeTaskType};
use acacia_behavior::script::BehaviorTaskField;
use acacia_core::playback::PlaybackResult;

use super::fixture::{Brain, Scene, Task, Value, graph};
use crate::playback::{TaskPlayback, keyed};

const PROBE: &str = "acacia.test.key";

/// What a key held when the probe read it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct KeyState {
    pub(super) current: Option<TaskPlayback>,
    pub(super) last: PlaybackResult,
    pub(super) held_by_task: bool,
}

/// What the key probe read, on the brain's owner.
#[derive(Clone, Debug, Default, PartialEq, Eq, acacia_ecs::Component)]
struct KeyLog(Vec<KeyState>);

/// Reads the playback under its key, as a later task would, and succeeds.
struct KeyProbe(u32);

impl NativeTask for KeyProbe {
    fn tick(&mut self, context: &mut NativeTaskContext<'_, '_>) -> LayerStatus {
        let world = context.world();
        let owner = context.owner();
        let keyed = keyed(context.state_mut(), self.0);
        let state = KeyState {
            last: keyed.read(world),
            current: keyed.current,
            held_by_task: keyed.held_by_task,
        };
        world.write::<KeyLog>(owner, move |log| log.0.push(state));
        LayerStatus::Success
    }
}

impl Brain {
    /// What `key` holds once nothing runs, read by a task of a graph the
    /// brain swaps to, which shares the brain's task state.
    pub(super) fn key(&mut self, scene: &mut Scene, key: u32) -> KeyState {
        assert!(
            self.instance.vm().inspect().tasks.is_empty(),
            "a key is read once nothing runs"
        );
        scene.app.world.register_component::<KeyLog>("KeyLog");
        scene.app.world.add_component(self.owner, KeyLog::default());
        let mut set = NativeTaskSet::default();
        set.register(
            NativeTaskType::of_configured(
                PROBE,
                &[BehaviorTaskField::identifier("Key", true, 0)],
                |reader| reader.identifier("Key"),
                |key| KeyProbe(*key),
            )
            .expect("the probe declares"),
        )
        .expect("the probe registers");
        let probe = graph(&Task::new(PROBE).with("Key", Value::Id(key)).into());
        let tasks = set
            .bind(&probe, &|id| Err(format!("the probe names asset {id}")))
            .expect("the probe binds");
        self.evaluate(scene, |instance| instance.begin_swap(probe, false, tasks));
        self.evaluate(scene, |instance| instance.vm_mut().begin_tick(0.0));
        scene.read(self.owner, |log: &KeyLog| {
            *log.0.last().expect("the probe read the key")
        })
    }
}

/// The key's last result once nothing runs.
pub(super) fn last_result(scene: &mut Scene, brain: &mut Brain, key: u32) -> PlaybackResult {
    brain.key(scene, key).last
}
