use crate::{ActiveDelayTimer, BehaviorSnapshot, BtNodeStatus, RegionBody};

use super::BehaviorVm;
use super::arena::{RegionMachine, RuntimeArena, RuntimeId};

impl BehaviorVm {
    pub fn capture_snapshot(&self) -> BehaviorSnapshot {
        let graph = self.graph();
        let (current_state, previous_state) = match graph.region(graph.root_region()).body() {
            RegionBody::Fsm(definition) => (
                self.current_state()
                    .map(|state| definition.state(state).name().to_owned()),
                self.previous_state()
                    .map(|state| definition.state(state).name().to_owned()),
            ),
            RegionBody::BehaviorTree(_) => (None, None),
        };

        let mut active_path = Vec::new();
        let mut node_statuses = Vec::new();
        let mut active_delays = Vec::new();
        capture_runtime(
            graph,
            self.runtime_arena(),
            self.runtime_arena().root(),
            &mut active_path,
            &mut node_statuses,
            &mut active_delays,
        );

        BehaviorSnapshot::new(
            current_state,
            previous_state,
            self.status(),
            active_path,
            node_statuses,
            active_delays,
        )
    }
}

fn capture_runtime(
    graph: &crate::BehaviorGraph,
    arena: &RuntimeArena,
    runtime_id: RuntimeId,
    active_path: &mut Vec<String>,
    node_statuses: &mut Vec<BtNodeStatus>,
    active_delays: &mut Vec<ActiveDelayTimer>,
) {
    let entry = arena.entry(runtime_id);
    let region = graph.region(entry.region);
    match &entry.machine {
        RegionMachine::Fsm(runtime) => {
            let Some(current) = runtime.current_state() else {
                return;
            };
            let RegionBody::Fsm(definition) = region.body() else {
                unreachable!("FSM runtime has a behavior-tree definition");
            };
            active_path.push(format!(
                "{}:{}",
                region.name(),
                definition.state(current).name()
            ));
            for timer in runtime.timer_snapshots() {
                let from_state = timer
                    .from
                    .map(|state| definition.state(state).name().to_owned())
                    .unwrap_or_else(|| "*".to_owned());
                active_delays.push(ActiveDelayTimer::new(
                    region.name().to_owned(),
                    from_state,
                    definition.state(timer.to).name().to_owned(),
                    timer.elapsed,
                    timer.delay,
                ));
            }
            if let Some(body) = entry.fsm_body {
                capture_runtime(
                    graph,
                    arena,
                    body,
                    active_path,
                    node_statuses,
                    active_delays,
                );
            }
        }
        RegionMachine::Bt(runtime) => {
            active_path.push(format!("{}:bt", region.name()));
            node_statuses.extend(
                runtime
                    .snapshot()
                    .into_iter()
                    .map(|node| BtNodeStatus::new(node.path, node.kind, node.status)),
            );
            // Node paths do not name their tree, so regions under `Run` report their states and
            // timers but not their nodes.
            for child in arena.bt_run_children(runtime_id) {
                capture_runtime(
                    graph,
                    arena,
                    child,
                    active_path,
                    &mut Vec::new(),
                    active_delays,
                );
            }
        }
    }
}
