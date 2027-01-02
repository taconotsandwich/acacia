use acacia_core::Entity;
use acacia_editor::{
    presentation::{play::play_chrome_state, preview::world_viewport_context},
    state::EditorPanelSnapshot,
};
use acacia_ui_api::{DomRect, UIBindingId, UIValue};
use acacia_ui_mount::CheckVisibilityOptions;
use acacia_ui_mount::dom::Document;
use acacia_ui_mount::engine::element_layout_rect;
use acacia_window::WindowInputFrames;

/// Asks for an element that is displayed and whose `visibility` shows it.
pub fn shown() -> CheckVisibilityOptions {
    CheckVisibilityOptions::default().with_visibility_property(true)
}

pub fn text(doc: &Document<'_>, name: &str, text: &str) {
    let _ = doc.set_binding(UIBindingId::from_name(name), UIValue::Text(text.to_owned()));
}

pub fn flag(doc: &Document<'_>, name: &str, value: bool) {
    let _ = doc.set_binding(UIBindingId::from_name(name), UIValue::Boolean(value));
}

pub fn number(doc: &Document<'_>, name: &str, value: f64) {
    let _ = doc.set_binding(UIBindingId::from_name(name), UIValue::Number(value));
}

pub fn rect(doc: &Document<'_>, prefix: &str, rect: [f32; 4]) {
    for (suffix, value) in ["x", "y", "w", "h"].into_iter().zip(rect) {
        number(doc, &format!("{prefix}-{suffix}"), f64::from(value));
    }
}

pub fn size(doc: &Document<'_>, prefix: &str, size: [f32; 2]) {
    number(doc, &format!("{prefix}-w"), f64::from(size[0]));
    number(doc, &format!("{prefix}-h"), f64::from(size[1]));
}

pub fn publish(doc: &Document<'_>, snapshot: &EditorPanelSnapshot) {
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
        flag(doc, name, value);
    }
    let play_status = if play.playing {
        play_status(play.label, snapshot)
    } else {
        String::new()
    };
    let shortcut = if cfg!(target_os = "macos") { "⌘K" } else { "Ctrl+K" };
    for (name, value) in [
        ("selected-node", snapshot.selected_node_name.as_str()),
        ("top-project-name", project_label),
        ("command-palette-shortcut", shortcut),
        ("status-mode", mode_label),
        ("status-mode-class", mode_class),
        ("status-context", context.as_str()),
        ("status-play", play_status.as_str()),
        ("status-warning-count", warning_count.as_str()),
        ("status-error-count", error_count.as_str()),
    ] {
        text(doc, name, value);
    }
}

/// The state of Play, with the games that still wait to start.
fn play_status(label: &str, snapshot: &EditorPanelSnapshot) -> String {
    let waiting: Vec<_> = snapshot
        .play_instances
        .iter()
        .filter(|game| game.is_waiting())
        .map(|game| game.name.as_str())
        .collect();
    let counted = match waiting.len() {
        0 => return label.to_owned(),
        1 => "1 game waits".to_owned(),
        count => format!("{count} games wait"),
    };
    format!("{label} | {counted}: {}", waiting.join(", "))
}

pub fn publish_transport(
    doc: &Document<'_>,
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
        flag(doc, name, value);
    }
    text(doc, "transport-pause", if play.paused { "active" } else { "" });
    text(
        doc,
        "transport-pause-tooltip",
        if play.paused {
            "Resume play mode"
        } else {
            "Pause play mode"
        },
    );
}

/// Whether `element` is absent from `doc` or currently hidden.
pub fn element_hidden(doc: &Document<'_>, element: Entity) -> bool {
    doc.get_element(element).is_none_or(|el| !el.check_visibility(shown()))
}

/// Whether element `id` is absent from `doc` or currently hidden.
pub fn element_hidden_by_id(doc: &Document<'_>, id: &str) -> bool {
    doc.get_element_by_id(id).is_none_or(|el| !el.check_visibility(shown()))
}

/// Laid-out bounding rectangle of `element`, or `None` if unmounted or not yet laid out.
pub fn element_rect(doc: &Document<'_>, element: Entity) -> Option<DomRect> {
    let el = doc.get_element(element)?;
    element_layout_rect(&el)
}

/// Laid-out bounding rectangle of element `id`, or `None` if absent or not yet laid out.
pub fn element_rect_by_id(doc: &Document<'_>, id: &str) -> Option<DomRect> {
    let el = doc.get_element_by_id(id)?;
    element_layout_rect(&el)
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
    frames
        .get(acacia_core::engine::window_id_from_raw(window))
        .map_or(cancel_when_missing, pressed)
}
