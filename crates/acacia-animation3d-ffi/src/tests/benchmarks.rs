use super::*;
use acacia_scripting_core::script_commands::is_deferred;
use acacia_scripting_ffi::domain_commands::take_domain_commands;

#[test]
fn dropping_scene_exits_deferred_mode() {
    let s = scene();
    enter_deferred();
    assert!(is_deferred());
    drop(s);
    assert!(!is_deferred());
}

#[test]
fn dispatch_workload_flush_drains_deferred_commands_and_exits_deferred_mode() {
    let mut workload = AnimationDispatchWorkload::new(1, true);
    assert!(is_deferred());
    assert!(take_domain_commands().is_empty());

    workload.run();
    workload.flush();
    assert!(!is_deferred());
    assert!(take_domain_commands().is_empty());
}
