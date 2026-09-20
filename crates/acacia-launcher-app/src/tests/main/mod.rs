#[test]
fn delete_banner_gates_actions_on_remove_and_trash_booleans() {
    let ui_src = include_str!("../../../ui/workspace.slint");
    assert!(
        !ui_src.contains("pending-delete-external"),
        "workspace.slint: the external-only delete gating must be replaced by the \
         remove/trash booleans"
    );
    assert!(
        ui_src.contains("if root.pending-delete-can-remove:"),
        "workspace.slint: Remove from List must be gated on pending-delete-can-remove"
    );
    assert!(
        ui_src.contains("if root.pending-delete-can-trash:"),
        "workspace.slint: Move to Trash must be gated on pending-delete-can-trash"
    );
}

#[test]
fn launcher_lists_have_no_inert_per_row_wheel_scaffolding() {
    let ui_src = include_str!("../../../ui/main.slint");

    assert!(
        !ui_src.contains("WheelScrollArea"),
        "main.slint: the inert X3 WheelScrollArea workaround must be fully removed"
    );
    assert!(
        !ui_src.contains("list-viewport-y") && !ui_src.contains("target-viewport-y"),
        "main.slint: the inert X3 forwarded-viewport plumbing must be fully removed"
    );
    assert!(
        !ui_src.contains("scroll-event(event) => {"),
        "main.slint: the inert X3 row scroll-event handler must be fully removed"
    );
}

#[test]
fn wheel_scroll_hook_is_installed_on_the_launcher_window() {
    let main_src = include_str!("../../main.rs");
    assert!(
        main_src.contains("install_wheel_scroll_hook(window.window());"),
        "the launcher window must install the wheel-scroll hook at startup"
    );
}
