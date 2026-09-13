use super::*;

#[cfg(unix)]
mod declaration_reload;

#[test]
fn follow_up_is_consumed_only_by_its_build_completion() {
    let mut work = BuildWork::new();
    let plugins = EditorJobId::from_u64(11);
    let scripts = EditorJobId::from_u64(12);
    work.deferred_play = Some(plugins);
    work.follow_up_script_build = Some(plugins);
    assert_eq!(work.take_follow_up(scripts), (false, false));
    assert_eq!(work.take_follow_up(plugins), (true, true));
    assert_eq!(work.take_follow_up(plugins), (false, false));
    work.deferred_play = Some(scripts);
    assert_eq!(work.take_follow_up(scripts), (true, false));
}
