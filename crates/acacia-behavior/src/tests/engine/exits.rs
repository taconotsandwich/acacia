//! How a native activation ends: the VM's exits with their causes, and the
//! host ending what the VM no longer reports.

use acacia_ecs::WorldAccess;

use super::{Host, Log, PROBE, node, probe, probe_set, task, tree, work_and_rest};
use crate::engine::TaskWorld;
use crate::{BehaviorGraph, BehaviorOwner, BehaviorRuntimeSet, BtNodeKind, ExitCause, VmYield};

fn running(label: &'static str) -> Host {
    let mut host = Host::new(tree(|bytes| task(bytes, PROBE, Some(&probe(label, 0)))), &probe_set());
    host.tick();
    host.take_log();
    host
}

fn two_running() -> Host {
    let graph = tree(|bytes| {
        node(bytes, BtNodeKind::Parallel, None, None, 2);
        task(bytes, PROBE, Some(&probe("a", 0)));
        task(bytes, PROBE, Some(&probe("b", 0)));
    });
    let mut host = Host::new(graph, &probe_set());
    host.tick();
    host.take_log();
    host
}

#[test]
fn a_stop_ends_a_native_task_as_cancelled_or_disabled() {
    for cause in [ExitCause::Cancelled, ExitCause::Disabled] {
        let mut host = running("stopped");

        host.run(|instance| instance.vm_mut().begin_stop(cause));

        assert_eq!(
            host.take_log(),
            [
                format!("exit stopped {cause:?}"),
                format!("host exit {PROBE} {cause:?}")
            ]
        );
    }
}

#[test]
fn a_reset_ends_a_native_task_as_reset() {
    let mut host = running("reset");

    host.run(|instance| instance.vm_mut().begin_reset());

    assert_eq!(
        host.take_log(),
        ["exit reset Reset", &format!("host exit {PROBE} Reset")]
    );
}

#[test]
fn a_forced_state_preempts_a_native_task() {
    let graph = work_and_rest(|bytes| task(bytes, PROBE, Some(&probe("work", 0))));
    let mut host = Host::new(graph, &probe_set());
    host.tick();
    assert_eq!(
        host.take_log(),
        ["host state"],
        "the first tick enters the initial state"
    );
    host.tick();
    assert_eq!(host.take_log(), ["enter work", "tick work 1 0.25"]);

    host.run(|instance| instance.vm_mut().begin_force_state("Root", "Rest"));

    assert_eq!(
        host.take_log(),
        [
            "exit work Preempted",
            &format!("host exit {PROBE} Preempted"),
            "host state"
        ]
    );
}

#[test]
fn ending_the_tasks_ends_the_latest_first() {
    let mut host = two_running();
    let tasks = TaskWorld::immediate(WorldAccess::from_shared(&host.world));

    host.instance.end_tasks(&tasks, ExitCause::Cancelled);
    host.instance.end_tasks(&tasks, ExitCause::Disabled);

    assert_eq!(host.take_log(), ["exit b Cancelled", "exit a Cancelled"]);
}

#[test]
fn removing_the_owner_ends_its_native_tasks_as_owner_lost() {
    let Host { world, owner, instance } = running("released");
    let mut set = BehaviorRuntimeSet::default();
    set.insert(instance);

    let released = set.remove_owner(
        BehaviorOwner::new(owner, 1, 1),
        &TaskWorld::immediate(WorldAccess::from_shared(&world)),
    );

    assert_eq!(released.instances, 1);
    assert_eq!(
        released.exits.iter().map(|exit| exit.cause).collect::<Vec<_>>(),
        [ExitCause::OwnerLost]
    );
    let log = world.get_component::<Log>(owner).expect("the owner logs");
    assert_eq!(log.0, ["exit released OwnerLost"]);
}

#[test]
fn an_activation_whose_exit_the_vm_dropped_ends_with_its_owner() {
    let mut host = two_running();
    let first_exit = {
        let tasks = TaskWorld::immediate(WorldAccess::from_shared(&host.world));
        let first = host.instance.vm_mut().begin_stop(ExitCause::Cancelled);
        host.instance.drive(&tasks, first).expect("the stop begins")
    };
    assert!(matches!(first_exit, VmYield::TaskExited(exit) if exit.cause == ExitCause::Cancelled));
    host.instance
        .vm_mut()
        .cancel_operation()
        .expect("the stop is abandoned");
    let stopped = host.take_log();

    let Host { world, owner, instance } = host;
    let mut set = BehaviorRuntimeSet::default();
    set.insert(instance);
    let released = set.remove_owner(
        BehaviorOwner::new(owner, 1, 1),
        &TaskWorld::immediate(WorldAccess::from_shared(&world)),
    );

    assert!(released.exits.is_empty(), "the VM reported every exit it will");
    let log = world.get_component::<Log>(owner).expect("the owner logs");
    let [stopped] = stopped.as_slice() else {
        panic!("one native task heard the stop: {stopped:?}");
    };
    let [lost] = log.0.as_slice() else {
        panic!("one native task heard the owner go: {:?}", log.0);
    };
    let label = |line: &str| line.split(' ').nth(1).unwrap_or_default().to_string();
    assert!(stopped.ends_with(" Cancelled") && lost.ends_with(" OwnerLost"));
    assert_ne!(label(stopped), label(lost));
}

#[test]
fn a_graph_without_native_tasks_runs_as_the_host_answers_it() {
    let graph: BehaviorGraph = tree(|bytes| task(bytes, "Managed", None));
    let mut host = Host::new(graph, &probe_set());

    host.tick();
    host.run(|instance| instance.vm_mut().begin_stop(ExitCause::Cancelled));
    let tasks = TaskWorld::immediate(WorldAccess::from_shared(&host.world));
    host.instance.end_tasks(&tasks, ExitCause::Cancelled);

    assert_eq!(host.take_log(), ["host leaf Managed", "host exit Managed Cancelled"]);
}
