#[test]
fn editor_application_teardown_stops_background_drivers_before_render_resources() {
    let application = include_str!("../../app/application.rs");
    let mut cursor = application
        .find("drop(self.live_endpoint.take())")
        .expect("live transport must have explicit teardown");
    for step in [
        "drop(self.viewport_timer.take())",
        "actions.background().shutdown()",
        "actions.ui().floating_windows().release_all_windows()",
        "actions.render().shutdown()",
        "actions.ui().thumbnails().clear_all()",
        "actions.ui().toasts().clear()",
        "drop(viewport_input)",
        "drop(actions)",
        "drop(self.window.take())",
        "drop(self.gpu_context.take())",
    ] {
        cursor = application[cursor..]
            .find(step)
            .map(|index| cursor + index)
            .unwrap_or_else(|| panic!("EditorApplication teardown must contain `{step}` in order"));
    }
}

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
