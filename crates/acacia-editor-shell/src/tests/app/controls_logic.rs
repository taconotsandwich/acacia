//! Source-level contract for the `ControlLogic` Slint global backing the
//! editor's native controls with `acacia-ui-controls`. Globals are
//! per-window-instance in Slint, so the failure this guards against is a window
//! whose `ControlLogic` was never wired: every query silently returns `0.0`.
//! The guard pins (a) the six pure callbacks on the global, (b) all six Rust
//! setters, and (c) a wiring call at BOTH the main-window and floating-window
//! sites -- the exact split the asset drag-payload helpers already observe.

/// Every pure callback the global declares must have a matching Rust setter, and
/// both must exist as named -- the reactive bindings that will consume them can
/// only reach one Rust implementation of the widget math through this bridge.
#[test]
fn control_logic_declares_and_wires_all_six_callbacks() {
    let logic_slint = include_str!("../../../ui/logic.slint");
    let controls_logic = include_str!("../../app/controls_logic.rs");

    // Pairs of (Slint pure-callback declaration, Rust setter) that must move in
    // lockstep. A missing setter leaves a declared query unanswered.
    for (declaration, setter) in [
        ("pure callback fraction(", "on_fraction"),
        ("pure callback value-at-fraction(", "on_value_at_fraction"),
        ("pure callback value-from-pointer(", "on_value_from_pointer"),
        ("pure callback linear-value(", "on_linear_value"),
        ("pure callback step-value(", "on_step_value"),
        ("pure callback format-value(", "on_format_value"),
    ] {
        assert!(
            logic_slint.contains(declaration),
            "logic.slint must declare the pure callback `{declaration}...`"
        );
        assert!(
            controls_logic.contains(setter),
            "controls_logic.rs must set `{setter}` for the matching callback"
        );
    }

    // The global is exported from the compiled root so Rust reaches it on every
    // window type; without the export `crate::ControlLogic` would not exist.
    let main_slint = include_str!("../../../ui/main.slint");
    assert!(
        main_slint.contains("import { ControlLogic } from \"logic.slint\";"),
        "main.slint must import the ControlLogic global"
    );
    let export = main_slint
        .lines()
        .find(|line| line.trim_start().starts_with("export {"))
        .expect("main.slint must re-export its globals");
    assert!(
        export.contains("ControlLogic"),
        "main.slint must re-export ControlLogic alongside EditorActions so Rust \
         can reach it on the main window and every floating panel"
    );
}

/// The wiring must run for BOTH window kinds. It is wired once, from the action
/// registry, against whichever window the surface names -- and both window
/// constructors run that one registry. A missing call at either site is the
/// silently-unwired-window failure this whole module exists to catch.
#[test]
fn wire_controls_logic_is_called_for_both_window_types() {
    let action_registry = include_str!("../../app/action_registry.rs");
    let application = include_str!("../../app/application.rs");
    let dock_floating = include_str!("../../app/dock_floating.rs");

    assert!(
        action_registry.contains("wire_controls_logic(surface);"),
        "wire_actions must wire ControlLogic on the surface it is installing against"
    );
    assert!(
        application.contains("wire_actions(ActionSurface::main(&window), &actions);"),
        "the main window must reach ControlLogic through the one registry"
    );
    assert!(
        dock_floating
            .contains("wire_actions(ActionSurface::floating(&floating, window), actions);"),
        "the floating-panel constructor must reach ControlLogic through the same registry"
    );
}
