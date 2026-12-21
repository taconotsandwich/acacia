use acacia_core::Entity;
use acacia_editor::{
    presentation::{play::play_chrome_state, preview::world_viewport_context},
    state::EditorPanelSnapshot,
};
use acacia_ui_api::{UIBindingId, UIDocumentInstanceId, UIValue};
use acacia_ui_script::{UIPresentationCommands, UIPresentationSnapshot};
use acacia_window::{WindowId, WindowInputFrames};

pub fn text(commands: &mut UIPresentationCommands, document: UIDocumentInstanceId, name: &str, text: &str) {
    let value = commands.text_value(text);
    commands.set_binding(document, UIBindingId::from_name(name), value);
}

pub fn flag(commands: &mut UIPresentationCommands, document: UIDocumentInstanceId, name: &str, value: bool) {
    commands.set_binding(document, UIBindingId::from_name(name), UIValue::boolean(value));
}

pub fn number(commands: &mut UIPresentationCommands, document: UIDocumentInstanceId, name: &str, value: f64) {
    commands.set_binding(document, UIBindingId::from_name(name), UIValue::number(value));
}

pub fn rect(commands: &mut UIPresentationCommands, document: UIDocumentInstanceId, prefix: &str, rect: [f32; 4]) {
    for (suffix, value) in ["x", "y", "w", "h"].into_iter().zip(rect) {
        number(commands, document, &format!("{prefix}-{suffix}"), f64::from(value));
    }
}

pub fn size(commands: &mut UIPresentationCommands, document: UIDocumentInstanceId, prefix: &str, size: [f32; 2]) {
    number(commands, document, &format!("{prefix}-w"), f64::from(size[0]));
    number(commands, document, &format!("{prefix}-h"), f64::from(size[1]));
}

pub fn publish(commands: &mut UIPresentationCommands, document: UIDocumentInstanceId, snapshot: &EditorPanelSnapshot) {
    let play = play_chrome_state(snapshot.play_session_state);
    let (label, detail, _, _) = world_viewport_context(snapshot);
    let context = if detail.is_empty() {
        label
    } else {
        format!("{label} | {detail}")
    };
    let project_label = if snapshot.project_name.is_empty() {
        "No Project"
    } else {
        snapshot.project_name.as_str()
    };
    let (mode_label, mode_class) = if play.paused {
        ("PAUSED", "paused")
    } else if play.playing {
        ("PLAY", "playing")
    } else {
        ("EDIT", "edit")
    };
    let (warnings, errors) = acacia_editor::presentation::activity::log_problem_counts(snapshot);
    let warning_count = warnings.to_string();
    let error_count = errors.to_string();
    for (name, value) in [("status-has-warnings", warnings > 0), ("status-has-errors", errors > 0)] {
        flag(commands, document, name, value);
    }
    let shortcut = if cfg!(target_os = "macos") { "⌘K" } else { "Ctrl+K" };
    for (name, value) in [
        ("selected-node", snapshot.selected_node_name.as_str()),
        ("top-project-name", project_label),
        ("command-palette-shortcut", shortcut),
        ("status-mode", mode_label),
        ("status-mode-class", mode_class),
        ("status-context", context.as_str()),
        ("status-play", if play.playing { play.label } else { "" }),
        ("status-warning-count", warning_count.as_str()),
        ("status-error-count", error_count.as_str()),
    ] {
        let value = commands.text_value(value);
        commands.set_binding(document, UIBindingId::from_name(name), value);
    }
}

pub fn publish_transport(
    commands: &mut UIPresentationCommands,
    document: UIDocumentInstanceId,
    snapshot: &EditorPanelSnapshot,
    workflow: &crate::workflow::EditorWorkflow,
) {
    let play = play_chrome_state(snapshot.play_session_state);
    for (name, value) in [
        ("transport-playing", play.playing),
        ("transport-stopped", !play.playing),
        ("transport-can-play", play.can_enter && !workflow.is_building),
        ("transport-can-pause", play.can_pause),
        ("transport-can-step", play.can_step),
    ] {
        flag(commands, document, name, value);
    }
    text(
        commands,
        document,
        "transport-pause",
        if play.paused { "active" } else { "" },
    );
    text(
        commands,
        document,
        "transport-pause-tooltip",
        if play.paused {
            "Resume play mode"
        } else {
            "Pause play mode"
        },
    );
}

/// Whether `element` is absent from `snapshot` or currently hidden.
pub fn element_hidden(snapshot: &UIPresentationSnapshot, element: Entity) -> bool {
    snapshot.element(element).is_none_or(|element| !element.visible.get())
}

/// Whether `Keyboard/Escape` was pressed in `window`, or `cancel_when_missing`
/// if no input frame is present for `window`.
pub fn escape_pressed(frames: &WindowInputFrames, window: u64, cancel_when_missing: bool) -> bool {
    let pressed = |frame: &acacia_window::WindowInputFrame| {
        frame
            .key_transitions()
            .iter()
            .any(|edge| edge.pressed && edge.control_path == "Keyboard/Escape")
    };
    frames.get(WindowId(window)).map_or(cancel_when_missing, pressed)
}
