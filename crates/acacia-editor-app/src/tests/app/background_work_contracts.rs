#[test]
fn project_window_teardown_reaps_without_killing_live_siblings() {
    let source = include_str!("../../../../acacia-editor-host/src/project_window.rs");
    let production = source.split("\n#[cfg(test)]").next().unwrap_or(source);

    assert!(production.contains("children: RefCell<Vec<Child>>,"));
    assert!(production.contains("child.try_wait()"));
    assert!(production.contains("impl Drop for ProjectWindowCoordinator"));
    assert!(production.contains("reap_finished_children(self.children.get_mut());"));
    for blocking_or_destructive in [".kill(", ".wait(", ".wait_with_output(", "kill_on_drop"] {
        assert!(
            !production.contains(blocking_or_destructive),
            "sibling editor lifecycle must not use `{blocking_or_destructive}`"
        );
    }
}
