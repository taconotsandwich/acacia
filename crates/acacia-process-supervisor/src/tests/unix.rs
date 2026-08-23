use std::process::{Command, Stdio};

use super::*;

fn spawn_exited_child() -> Child {
    let mut command = Command::new("/usr/bin/true");
    command.stdout(Stdio::null()).stderr(Stdio::null());
    prepare(&mut command);
    let mut child = command.spawn().expect("spawn a child that exits at once");
    while !child_has_exited(&mut child).expect("probe the child for its exit") {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    child
}

// macOS answers getpgid for live processes only, so a child that finishes before
// the parent looks its group up is refused with ESRCH even though the child has
// not been reaped. Preparing the command already fixed the group, so attaching
// has to succeed on that answer instead of failing the whole spawn.
#[test]
fn a_child_that_exits_before_the_lookup_still_attaches_to_its_own_group() {
    let mut child = spawn_exited_child();

    let group = ProcessGroup::attach(&child).expect("attach a child that has already exited");

    assert_eq!(
        group.id,
        libc::pid_t::try_from(child.id()).expect("child pid")
    );
    child.wait().expect("reap the child");
}

// An unreaped exit leaves a group the kernel refuses to signal, which is not a
// containment failure: there is nothing left in it to terminate.
#[test]
fn terminating_a_group_holding_only_an_unreaped_exit_succeeds() {
    let mut child = spawn_exited_child();
    let group = ProcessGroup::attach(&child).expect("attach a child that has already exited");

    group
        .terminate()
        .expect("terminate a group with nothing to signal");
    abort_prepared(&child).expect("abort a prepared child with nothing to signal");

    child.wait().expect("reap the child");
}
