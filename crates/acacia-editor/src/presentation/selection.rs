use crate::state::EditorPanelSnapshot;

/// Resolve a click on `clicked` into the next multi-selection set:
/// - shift (`range`): the contiguous run between the anchor and the clicked row
///   in the current visible order;
/// - ctrl (`additive`): toggle the clicked id in the existing set;
/// - plain: a single-element set.
pub fn compute_selection(
    clicked: &str,
    additive: bool,
    range: bool,
    anchor: &str,
    current: &[String],
    visible: &[String],
) -> Vec<String> {
    if range && !anchor.is_empty() {
        if let (Some(start), Some(end)) = (
            visible.iter().position(|id| id == anchor),
            visible.iter().position(|id| id == clicked),
        ) {
            let (low, high) = if start <= end {
                (start, end)
            } else {
                (end, start)
            };
            return visible[low..=high].to_vec();
        }
        return vec![clicked.to_string()];
    }
    if additive {
        let mut set = current.to_vec();
        if let Some(pos) = set.iter().position(|id| id == clicked) {
            set.remove(pos);
        } else {
            set.push(clicked.to_string());
        }
        return set;
    }
    vec![clicked.to_string()]
}

/// Resolve a viewport click-pick into the next multi-selection set. 3D space has
/// no row order, so a modifier-held (`additive`) click always *toggles* the
/// picked node in/out of the current set (matching the hierarchy's Ctrl/Cmd
/// behavior), and an additive click on empty space (`picked` is `None`) keeps
/// the current selection. A plain (non-additive) click replaces the set with the
/// picked node, or leaves it unchanged when nothing was picked (today's empty-
/// click behavior). The caller decides `additive` from `shift || control` (Slint
/// maps Cmd to `control` on macOS).
pub fn viewport_selection_toggle(
    picked: Option<&str>,
    current: &[String],
    additive: bool,
) -> Vec<String> {
    match (additive, picked) {
        (true, Some(picked)) => {
            let mut set = current.to_vec();
            if let Some(pos) = set.iter().position(|id| id == picked) {
                set.remove(pos);
            } else {
                set.push(picked.to_string());
            }
            set
        }
        (true, None) => current.to_vec(),
        (false, Some(picked)) => vec![picked.to_string()],
        (false, None) => current.to_vec(),
    }
}

/// Pick the active node after a selection change. It must be a member of the new
/// set so the session invariant (the active node is always part of the
/// multi-selection set) holds: the clicked id when it survived, else a remaining
/// member, else the clicked id as the single active selection when Ctrl-remove
/// emptied the set.
pub fn active_after_selection(next: &[String], clicked: &str) -> String {
    if next.iter().any(|id| id == clicked) {
        clicked.to_string()
    } else if let Some(last) = next.last() {
        last.clone()
    } else {
        clicked.to_string()
    }
}

/// Compose the "Marked: \<name\>" cue shown after the reparent source is set,
/// falling back to a generic label when the node has no display name.
pub fn reparent_mark_status(selected_name: &str) -> String {
    if selected_name.is_empty() {
        "Marked: (unnamed node)".to_string()
    } else {
        format!("Marked: {selected_name}")
    }
}

/// Project name decorated with a dirty marker so the chrome reflects unsaved
/// edits without a dedicated property.
pub fn project_label(snapshot: &EditorPanelSnapshot) -> String {
    if snapshot.is_project_dirty {
        String::from(format!("{} *", snapshot.project_name))
    } else {
        String::from(snapshot.project_name.as_str())
    }
}

pub fn create_target_dimension(snapshot: &EditorPanelSnapshot) -> &'static str {
    snapshot
        .nodes
        .iter()
        .find(|node| node.id == snapshot.selected_node_id)
        .map(|node| node.dimension().as_serialized_key())
        .unwrap_or("")
}
