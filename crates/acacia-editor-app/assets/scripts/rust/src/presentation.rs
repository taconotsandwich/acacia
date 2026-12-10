use crate::collection_elements::SetStyle;
use acacia_editor::{
    presentation::{play::play_chrome_state, preview::world_viewport_context},
    state::EditorPanelSnapshot,
};
use acacia_ui_api::{
    UiBindingId, UiDocumentInstanceId, UiElementId, UiLengthPercentage, UiPropertyValue, UiPropertyValueData, UiValue,
};
use acacia_ui_script::{UiPresentationCommands, UiPresentationSnapshot};
use acacia_window::{WindowId, WindowInputFrames};

pub fn text(commands: &mut UiPresentationCommands, document: UiDocumentInstanceId, name: &str, text: &str) {
    let value = commands.text_value(text);
    commands.set_binding(document, UiBindingId::from_name(name), value);
}

pub fn flag(commands: &mut UiPresentationCommands, document: UiDocumentInstanceId, name: &str, value: bool) {
    commands.set_binding(document, UiBindingId::from_name(name), UiValue::boolean(value));
}

pub fn publish(commands: &mut UiPresentationCommands, document: UiDocumentInstanceId, snapshot: &EditorPanelSnapshot) {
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
        commands.set_binding(document, UiBindingId::from_name(name), value);
    }
}

pub fn publish_transport(
    commands: &mut UiPresentationCommands,
    document: UiDocumentInstanceId,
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

pub fn length_value(value: UiLengthPercentage) -> UiPropertyValue {
    UiPropertyValue::new(UiPropertyValueData::LengthPercentage(value))
}

pub fn px_value(value: f32) -> UiPropertyValue {
    length_value(UiLengthPercentage::px(value))
}

pub fn percent_value(value: f32) -> UiPropertyValue {
    length_value(UiLengthPercentage::percent(value))
}

pub fn color_value(color: [u8; 4]) -> UiPropertyValue {
    UiPropertyValue::new(UiPropertyValueData::Color(
        color.map(|channel| f32::from(channel) / 255.0),
    ))
}

pub fn set_length(commands: &mut impl SetStyle, element: UiElementId, name: &str, value: UiLengthPercentage) {
    commands.set(
        element,
        acacia_ui_style::longhand_id(name).unwrap(),
        length_value(value),
    );
}

pub fn set_px(commands: &mut impl SetStyle, element: UiElementId, name: &str, value: f32) {
    set_length(commands, element, name, UiLengthPercentage::px(value));
}

pub fn set_percent(commands: &mut impl SetStyle, element: UiElementId, name: &str, value: f32) {
    set_length(commands, element, name, UiLengthPercentage::percent(value));
}

pub fn set_px_rect(commands: &mut impl SetStyle, element: UiElementId, rect: [f32; 4]) {
    for (name, value) in ["left", "top", "width", "height"].into_iter().zip(rect) {
        set_px(commands, element, name, value);
    }
}

pub fn set_rgba8(commands: &mut impl SetStyle, element: UiElementId, name: &str, color: [u8; 4]) {
    commands.set(element, acacia_ui_style::longhand_id(name).unwrap(), color_value(color));
}

/// Whether `element` is absent from `snapshot` or currently hidden.
pub fn element_hidden(snapshot: &UiPresentationSnapshot, element: UiElementId) -> bool {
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
