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

/// INVARIANT (finding N13): `AppWindow` must be resizable, mirroring the
/// editor's `MainWindow`. Fixed `width:`/`height:` bindings pin min == max,
/// which makes the winit backend report the window as non-resizable and
/// drops the native maximize control -- `preferred-width`/`preferred-height`
/// (leaving min != max) plus a `min-width`/`min-height` floor keeps the
/// window able to grow.
#[test]
fn app_window_is_resizable() {
    let main_src = include_str!("../../../ui/main.slint");
    let start = main_src
        .find("export component AppWindow")
        .expect("AppWindow must exist");
    let end = main_src[start..]
        .find("\n\n")
        .map(|n| start + n)
        .unwrap_or(main_src.len());
    let header = &main_src[start..end];

    assert!(
        header.contains("preferred-width:") && header.contains("preferred-height:"),
        "the window root must set preferred-width/preferred-height, not a fixed size"
    );
    assert!(
        header.contains("min-width:") && header.contains("min-height:"),
        "the window root must set a min-width/min-height floor"
    );
    assert!(
        !header.contains("\n    width:") && !header.contains("\n    height:"),
        "the window root must not ALSO bind a fixed width:/height: (that would re-pin \
         min == max)"
    );
    assert!(
        !header.contains("max-width:") && !header.contains("max-height:"),
        "the window root must not cap max-width/max-height (that re-pins min == max and \
         makes it non-resizable again)"
    );
}
