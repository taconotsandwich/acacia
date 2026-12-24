use acacia_ecs::system::function_system::System;
use acacia_ecs::{ExecutionPlacement, Phase, Schedule, ScheduleNodeKey, World};

/// Where the managed lifecycle graph installs its nodes: an app's frame
/// schedule, or the per-phase executors a script harness runs one pass at a
/// time. Both hold the same nodes and the same set ordering.
pub(crate) trait LifecycleGraphTarget {
    fn upsert_exclusive(
        &mut self,
        phase: Phase,
        key: ScheduleNodeKey,
        set: &str,
        system: impl FnMut(&mut World) + Send + 'static,
    );

    fn upsert_boxed(
        &mut self,
        phase: Phase,
        key: ScheduleNodeKey,
        set: &str,
        placement: ExecutionPlacement,
        system: Box<dyn System>,
    );

    fn remove(&mut self, phase: Phase, key: ScheduleNodeKey);

    fn order(&mut self, phase: Phase, before: &str, after: &str);

    fn clear_order_with_prefix(&mut self, phase: Phase, prefix: &str);
}

impl LifecycleGraphTarget for Schedule {
    fn upsert_exclusive(
        &mut self,
        phase: Phase,
        key: ScheduleNodeKey,
        set: &str,
        system: impl FnMut(&mut World) + Send + 'static,
    ) {
        self.upsert_exclusive_system(phase, key, set, system);
    }

    fn upsert_boxed(
        &mut self,
        phase: Phase,
        key: ScheduleNodeKey,
        set: &str,
        placement: ExecutionPlacement,
        system: Box<dyn System>,
    ) {
        self.upsert_boxed_system(phase, key, set, placement, system);
    }

    fn remove(&mut self, phase: Phase, key: ScheduleNodeKey) {
        self.remove_node(phase, key);
    }

    fn order(&mut self, phase: Phase, before: &str, after: &str) {
        self.configure_set_order(phase, before, after);
    }

    fn clear_order_with_prefix(&mut self, phase: Phase, prefix: &str) {
        self.clear_set_ordering_with_prefix(phase, prefix);
    }
}
