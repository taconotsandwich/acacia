//! The drive loop: native leaves answered in the runtime, everything else
//! returned to the host.

use std::num::NonZeroU32;

use acacia_core::Entity;
use acacia_ecs::WorldAccess;

use super::{Host, Log, PROBE, any_graph, node, probe, probe_set, task, tree};
use crate::engine::{NativeTask, NativeTaskContext, NativeTaskSet, NativeTaskType, TaskWorld};
use crate::script::BlackboardKey;
use crate::{BehaviorOutcome, BtNodeKind, LayerStatus, VmError, VmYield};

#[test]
fn the_host_sees_only_its_own_leaves() {
    let graph = tree(|bytes| {
        node(bytes, BtNodeKind::Parallel, None, None, 2);
        task(bytes, PROBE, Some(&probe("native", 0)));
        task(bytes, "Managed", None);
    });
    let mut host = Host::new(graph, &probe_set());

    assert_eq!(host.tick(), LayerStatus::Running);
    assert_eq!(
        host.take_log(),
        ["enter native", "tick native 1 0.25", "host leaf Managed"]
    );
    assert_eq!(host.tick(), LayerStatus::Running);
    assert_eq!(host.take_log(), ["tick native 2 0.25", "host leaf Managed"]);
}

#[test]
fn a_finished_native_task_exits_before_the_host_hears_of_it() {
    let graph = tree(|bytes| {
        node(bytes, BtNodeKind::Sequence, None, None, 2);
        task(bytes, PROBE, Some(&probe("first", 1)));
        task(bytes, "Managed", None);
    });
    let mut host = Host::new(graph, &probe_set());

    assert_eq!(host.tick(), LayerStatus::Running);
    assert_eq!(
        host.take_log(),
        [
            "enter first",
            "tick first 1 0.25",
            "exit first Completed",
            &format!("host exit {PROBE} Completed"),
            "host leaf Managed",
        ]
    );
}

#[test]
fn a_new_activation_starts_a_new_task() {
    let graph = tree(|bytes| task(bytes, PROBE, Some(&probe("again", 2))));
    let mut host = Host::new(graph, &probe_set());

    assert_eq!(host.tick(), LayerStatus::Running);
    assert_eq!(host.tick(), LayerStatus::Success);
    host.take_log();
    assert_eq!(host.tick(), LayerStatus::Running);

    assert_eq!(host.take_log(), ["enter again", "tick again 1 0.25"]);
}

#[test]
fn feedback_reaches_the_native_activation_and_then_the_host() {
    let graph = tree(|bytes| task(bytes, PROBE, Some(&probe("waits", 0))));
    let mut host = Host::new(graph, &probe_set());
    host.tick();
    host.take_log();
    let execution = host.probe_execution();

    let outcome = BehaviorOutcome { kind: 7, value: 9 };
    host.instance
        .vm_mut()
        .post_feedback(execution, outcome)
        .expect("the probe is live");
    host.tick();

    assert_eq!(
        host.take_log(),
        ["feedback waits 7 9", "host feedback 9", "tick waits 2 0.25"]
    );
}

#[test]
fn feedback_for_a_managed_activation_reaches_only_the_host() {
    let graph = tree(|bytes| {
        node(bytes, BtNodeKind::Parallel, None, None, 2);
        task(bytes, PROBE, Some(&probe("native", 0)));
        task(bytes, "Managed", None);
    });
    let mut host = Host::new(graph, &probe_set());
    host.tick();
    host.take_log();
    let inspection = host.instance.vm().inspect();
    let managed = inspection
        .tasks
        .iter()
        .find(|task| task.leaf == "Managed")
        .expect("managed runs");

    let outcome = BehaviorOutcome { kind: 1, value: 4 };
    host.instance
        .vm_mut()
        .post_feedback(managed.execution, outcome)
        .expect("managed is live");
    host.tick();

    assert_eq!(
        host.take_log(),
        ["host feedback 4", "tick native 2 0.25", "host leaf Managed"]
    );
}

#[test]
fn a_swap_binds_the_new_graph_once_the_vm_runs_it() {
    let old = tree(|bytes| task(bytes, PROBE, Some(&probe("old", 0))));
    let new = tree(|bytes| {
        node(bytes, BtNodeKind::Parallel, None, None, 2);
        task(bytes, "Managed", None);
        task(bytes, PROBE, Some(&probe("new", 0)));
    });
    let mut host = Host::new(old, &probe_set());
    host.tick();
    host.take_log();

    let tasks = probe_set().bind(&new, &any_graph).expect("the new graph binds");
    let status = host.run(|instance| instance.begin_swap(new, false, tasks));
    assert_eq!(status, LayerStatus::Running);
    host.tick();

    assert_eq!(
        host.take_log(),
        [
            "exit old Replaced",
            &format!("host exit {PROBE} Replaced"),
            "host leaf Managed",
            "enter new",
            "tick new 1 0.25",
        ]
    );
}

#[test]
fn a_graph_the_vm_moved_to_without_bindings_is_refused() {
    let graph = tree(|bytes| task(bytes, PROBE, Some(&probe("old", 0))));
    let mut host = Host::new(graph.clone(), &probe_set());
    let first = host.instance.vm_mut().begin_swap(graph, false);
    let tasks = TaskWorld::immediate(WorldAccess::from_shared(&host.world));

    assert_eq!(
        host.instance.drive(&tasks, first),
        Err(VmError::RuntimeInvariant(
            "the VM moved to a graph revision whose native tasks were not bound"
        ))
    );
}

#[test]
fn an_operation_the_vm_refuses_reaches_the_host_unchanged() {
    let graph = tree(|bytes| task(bytes, "Managed", None));
    let mut host = Host::new(graph, &probe_set());
    let tasks = TaskWorld::immediate(WorldAccess::from_shared(&host.world));
    let first = host.instance.vm_mut().continue_event();

    assert_eq!(host.instance.drive(&tasks, first), Err(VmError::NotWaitingForEvent));
    let first = host.instance.vm_mut().begin_tick(0.0);
    let yielded = host.instance.drive(&tasks, first);
    assert!(matches!(yielded, Ok(VmYield::Leaf(request)) if request.index == 0));
}

const SEEN: BlackboardKey<Vec<Option<Entity>>> = BlackboardKey::new("seen");

/// Records the targets 0, 1 and 2 resolve to, and how many activations
/// recorded before it, in the state they share.
struct Aim;

impl NativeTask for Aim {
    fn tick(&mut self, context: &mut NativeTaskContext<'_, '_>) -> LayerStatus {
        let seen: Vec<_> = (0..3).map(|target| context.target(target)).collect();
        let mut all = context.state().get_or_default(SEEN, Vec::new());
        all.extend(seen);
        context.state_mut().set(SEEN, all.clone());
        let line = format!("{all:?}");
        context
            .world()
            .write::<Log>(context.owner(), move |log| log.0.push(line));
        LayerStatus::Success
    }
}

#[test]
fn targets_name_the_owner_at_zero_and_what_the_host_bound() {
    let mut set = NativeTaskSet::default();
    set.register(NativeTaskType::of("acacia.test.aim", || Aim).expect("declares"))
        .expect("registers");
    let graph = tree(|bytes| task(bytes, "acacia.test.aim", Some(&0_u32.to_le_bytes())));
    let mut host = Host::new(graph, &set);
    let owner = host.owner;
    let other = host.world.spawn();
    let one = NonZeroU32::new(1).expect("one is not zero");
    host.instance.bind_target(one, other);
    host.instance
        .bind_target(NonZeroU32::new(2).expect("two is not zero"), other);
    host.instance
        .unbind_target(NonZeroU32::new(2).expect("two is not zero"));

    host.tick();
    host.instance.unbind_target(one);
    host.tick();

    let log = host.take_log();
    assert_eq!(log[0], format!("{:?}", [Some(owner), Some(other), None]));
    assert_eq!(
        log.iter().rev().find(|line| line.starts_with('[')),
        Some(&format!(
            "{:?}",
            [Some(owner), Some(other), None, Some(owner), None, None]
        ))
    );
}
