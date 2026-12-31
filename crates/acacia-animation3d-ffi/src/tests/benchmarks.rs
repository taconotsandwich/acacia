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

#[test]
fn parameter_workload_sets_and_reads_each_character_at_once_when_immediate() {
    let mut workload = AnimationParameterWorkload::new(3, false);
    assert!(!is_deferred());
    assert_eq!(workload.value(2), Some(0.0));

    workload.set();
    workload.get();
    assert_eq!(workload.value(0), Some(0.0));
    assert_eq!(workload.value(2), Some(2.0));
}

#[test]
fn parameter_workload_applies_deferred_sets_on_flush() {
    let mut workload = AnimationParameterWorkload::new(3, true);
    assert!(is_deferred());

    workload.set();
    workload.get();
    assert_eq!(workload.value(2), Some(0.0));
    workload.flush();
    assert!(!is_deferred());
    assert_eq!(workload.value(1), Some(1.0));
    assert_eq!(workload.value(2), Some(2.0));
}
