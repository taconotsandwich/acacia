use super::floating_wiring::surface_installed_callbacks;

/// INVARIANT: the panel-tab drag callbacks are installed on every window, like
/// every other panel action. The single DockState + drag overlay live on the
/// MAIN window; a tab dragged in a floating window must reach them or the drag
/// is a silent no-op. The dock-area origin (which the drag handlers use to
/// translate window-relative coordinates) is installed there too.
#[test]
fn panel_drag_callbacks_are_forwarded() {
    let installed = surface_installed_callbacks();
    for on_ident in [
        "on_panel_drag_started",
        "on_panel_drag_moved",
        "on_panel_drag_dropped",
        "on_panel_drag_cancelled",
        "on_dock_area_origin",
    ] {
        assert!(
            installed.contains(on_ident),
            "`{on_ident}` must be installed by an ActionSurface-taking installer \
                 so a floating-window tab drag reaches main"
        );
    }
}

/// INVARIANT: the drag overlay (avatar + drop-zone preview) is gated on
/// `panel-drag-active` and declared last in EditorWorkspace, above its dock and
/// New Project dialog. MainWindow then declares only ToastLayer and TooltipLayer
/// after the workspace, with TooltipLayer last. The avatar uses `Icons.grid`.
#[test]
fn panel_drag_overlay_is_gated_and_declared_last() {
    let main_src = include_str!("../../../ui/main.slint");
    let workspace_src = include_str!("../../../ui/editor_workspace.slint");

    let root_gate = "\n    if EditorBridge.panel-drag-active: Rectangle {";
    let gate_pos = workspace_src
        .find(root_gate)
        .expect("the drag overlay must be a root-level EditorWorkspace child");

    let dialog_pos = workspace_src
        .find("\n    if EditorBridge.new-project-dialog-open: NewProjectDialog {")
        .expect("the New Project dialog overlay must exist");
    assert!(
        dialog_pos < gate_pos,
        "the drag overlay must be declared after the New Project dialog"
    );
    assert!(
        !workspace_src[gate_pos + root_gate.len()..].contains("\n    if "),
        "the drag overlay must be EditorWorkspace's last root-level gated child"
    );

    let workspace_pos = main_src
        .find("root-scope := EditorWorkspace {")
        .expect("MainWindow must instantiate EditorWorkspace");
    let toast_pos = main_src
        .find("if EditorBridge.toast-rows.length > 0: ToastLayer {")
        .expect("MainWindow must instantiate ToastLayer");
    let tooltip_pos = main_src
        .find("if Tooltips.tooltip-text != \"\": TooltipLayer {")
        .expect("MainWindow must instantiate TooltipLayer");
    assert!(
        workspace_pos < toast_pos && toast_pos < tooltip_pos,
        "MainWindow overlays must stack workspace, toast, then tooltip"
    );
    assert!(
        !main_src[tooltip_pos + "if Tooltips.tooltip-text != \"\": TooltipLayer {".len()..]
            .contains("\n    if "),
        "TooltipLayer must be MainWindow's last root-level gated child"
    );

    let tail = &workspace_src[gate_pos..];

    // The avatar uses the genuine squares-2x2 heroicon, and the preview decodes
    // the zone encoding (center fill vs edge half-pane).
    assert!(
        tail.contains("source: Icons.grid;"),
        "the folded-square avatar must use the Icons.grid (squares-2x2) heroicon"
    );
    assert!(
        tail.contains("EditorBridge.panel-drag-title"),
        "the avatar must show the dragged panel's title"
    );
    assert!(
        tail.contains("EditorBridge.panel-drag-hovered-zone >= 0"),
        "the drop-zone preview must be gated on a resolved hovered zone"
    );
}
