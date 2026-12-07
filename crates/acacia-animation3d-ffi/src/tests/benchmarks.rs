use super::*;
use acacia_scripting_core::script_commands::is_deferred;

#[test]
fn dropping_scene_exits_deferred_mode() {
    let s = scene();
    enter_deferred();
    assert!(is_deferred());
    drop(s);
    assert!(!is_deferred());
}
