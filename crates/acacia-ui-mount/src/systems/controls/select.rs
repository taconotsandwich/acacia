//! The canonical selection and live option children of a select.

use acacia_ui_api::{SELECTION_MODE_ATTRIBUTE, UICommandError, UISelectionMode};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::{Appearance, GeneratedContent, PseudoElement};

use crate::mounted::{MountedDom, MountedSelection, MountedUIInstance, UISelectionKey};

#[derive(Clone, Debug, Default)]
pub struct SelectInteraction {
    pub active: Option<UISelectionKey>,
    pub prefix: String,
    pub typed_at: f64,
    /// The OS picker this select has up, as the window and the context
    /// request it was opened with, until its answer is applied.
    pub native_menu: Option<(acacia_window::WindowId, acacia_window::WindowContextMenuId)>,
}

pub fn is_select(view: MountedDom<'_>, node: u32) -> bool {
    view.node(node).tag == "select"
}

pub fn mode(view: MountedDom<'_>, node: u32) -> UISelectionMode {
    UISelectionMode::for_element(
        &view.node(node).tag,
        view.value(node, SELECTION_MODE_ATTRIBUTE),
        view.value(node, "multiple"),
    )
}

pub fn popup(view: MountedDom<'_>, select: u32) -> Option<u32> {
    is_select(view, select)
        .then(|| {
            view.children(select)
                .iter()
                .copied()
                .find(|&node| view.node(node).is_select_picker)
        })
        .flatten()
}

pub fn popup_owner(view: MountedDom<'_>, popup: u32) -> Option<u32> {
    view.node(popup)
        .is_select_picker
        .then(|| view.parent(popup).filter(|&parent| is_select(view, parent)))
        .flatten()
}

pub fn optgroup_owner(view: MountedDom<'_>, optgroup: u32) -> Option<u32> {
    if view.node(optgroup).tag != "optgroup" {
        return None;
    }
    popup_owner(view, view.parent(optgroup)?)
}

/// The select that owns a collection view placed either on the select itself
/// (targeting its picker popup) or on one of its `<optgroup>` children.
pub fn collection_owner(view: MountedDom<'_>, element: u32) -> Option<u32> {
    popup_owner(view, element).or_else(|| optgroup_owner(view, element))
}

pub fn option_owner(view: MountedDom<'_>, option: u32) -> Option<u32> {
    if view.node(option).tag != "option" {
        return None;
    }
    let parent = view.parent(option)?;
    popup_owner(view, parent).or_else(|| optgroup_owner(view, parent))
}

pub fn options(view: MountedDom<'_>, select: u32) -> Vec<u32> {
    let Some(popup) = popup(view, select) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for &child in view.children(popup) {
        match view.node(child).tag.as_str() {
            "option" => found.push(child),
            "optgroup" => {
                for &nested in view.children(child) {
                    if view.node(nested).tag == "option" {
                        found.push(nested);
                    }
                }
            }
            _ => {}
        }
    }
    found
}

/// Whether `option` is disabled directly or through its parent `<optgroup>`.
pub fn is_option_disabled(view: MountedDom<'_>, option: u32) -> bool {
    view.is_disabled(option)
        || view
            .parent(option)
            .is_some_and(|parent| view.node(parent).tag == "optgroup" && view.is_disabled(parent))
}

pub fn key(view: MountedDom<'_>, option: u32) -> UISelectionKey {
    view.live_node(option)
        .and_then(|live| live.state().item_key.clone())
        .unwrap_or_else(|| {
            UISelectionKey::Text(
                view.value(option, "value")
                    .map(str::to_owned)
                    .unwrap_or_else(|| label(view, option)),
            )
        })
}

pub fn eligible(view: MountedDom<'_>, select: u32) -> Vec<u32> {
    let visible = |node: u32| {
        let hidden_pending = view.is_hidden(node)
            && view
                .live_node(node)
                .is_some_and(|live| live.state().dirty.contains(DirtyFlags::STYLE_DIRTY));
        !hidden_pending
            && view.style(node).display != acacia_ui_style::Display::None
            && view.style(node).visibility == acacia_ui_style::Visibility::Visible
    };
    options(view, select)
        .into_iter()
        .filter(|&option| {
            !is_option_disabled(view, option)
                && visible(option)
                && view
                    .parent(option)
                    .filter(|&parent| view.node(parent).tag == "optgroup")
                    .is_none_or(visible)
        })
        .collect()
}

pub fn label(view: MountedDom<'_>, option: u32) -> String {
    view.value(option, "label")
        .map(str::to_owned)
        .unwrap_or_else(|| view.direct_text_content(option).unwrap_or_default())
}

/// The labels of the options a select has selected, in option order.
pub fn selected_label(view: MountedDom<'_>, select: u32) -> String {
    let labels: Vec<String> = options(view, select)
        .into_iter()
        .filter(|&option| view.selection(select).keys.contains(&key(view, option)))
        .map(|option| label(view, option))
        .collect();
    labels.join(", ")
}

pub fn display(view: MountedDom<'_>, select: u32) -> String {
    let labels = selected_label(view, select);
    if labels.is_empty() {
        view.value(select, "placeholder").unwrap_or_default().to_owned()
    } else {
        labels
    }
}

/// The `button` a select was written with in front of its options, which it
/// shows in place of the label it would draw itself.
pub fn button(view: MountedDom<'_>, select: u32) -> Option<u32> {
    if !is_select(view, select) {
        return None;
    }
    view.children(select)
        .iter()
        .copied()
        .find(|&node| view.node(node).tag == "button")
}

/// The first `selectedcontent` inside a select's button: the element that
/// mirrors the labels of the options the select has selected.
pub fn selected_content(view: MountedDom<'_>, select: u32) -> Option<u32> {
    let mut pending = vec![button(view, select)?];
    while let Some(node) = pending.pop() {
        if view.node(node).tag == "selectedcontent" {
            return Some(node);
        }
        pending.extend(view.children(node).iter().rev().copied());
    }
    None
}

/// Resolve the two public single-selection facets into one record. Invalid
/// keys and positions leave the control untouched on every write surface.
pub fn normalize(
    view: MountedDom<'_>,
    select: u32,
    selection: MountedSelection,
) -> Result<MountedSelection, UICommandError> {
    let options = options(view, select);
    let keys: Vec<_> = options.iter().map(|&option| key(view, option)).collect();
    if keys.iter().enumerate().any(|(at, key)| keys[at + 1..].contains(key)) {
        return Err(UICommandError::WrongValueKind);
    }
    match mode(view, select) {
        UISelectionMode::Single => {
            if selection.keys.len() > 1 {
                return Err(UICommandError::WrongValueKind);
            }
            let position = match selection.keys.first() {
                Some(key) => Some(
                    keys.iter()
                        .position(|known| known == key)
                        .ok_or(UICommandError::WrongValueKind)?,
                ),
                None => selection
                    .index
                    .map(|index| {
                        usize::try_from(index)
                            .ok()
                            .filter(|&index| index < keys.len())
                            .ok_or(UICommandError::WrongValueKind)
                    })
                    .transpose()?,
            };
            Ok(MountedSelection {
                index: position.map(|at| at as i64),
                keys: position.map(|at| vec![keys[at].clone()]).unwrap_or_default(),
            })
        }
        UISelectionMode::Multiple => {
            if selection.index.is_some()
                || selection
                    .keys
                    .iter()
                    .enumerate()
                    .any(|(at, key)| !keys.contains(key) || selection.keys[at + 1..].contains(key))
            {
                return Err(UICommandError::WrongValueKind);
            }
            Ok(selection)
        }
        UISelectionMode::None => Err(UICommandError::PropertyNotWritable),
    }
}

pub fn initialize(state: &mut MountedUIInstance) {
    let mut cursor = 0u32;
    while let Some(select) = state.next_live_index(cursor) {
        cursor = select + 1;
        if !is_select(state.view(), select) {
            continue;
        }
        initialize_one(state, select);
    }
}

/// Give `select` its default selection (HTML §4.10.7, selectedness setting
/// algorithm): every option carrying `selected`, or in a single select the
/// last of them, else its first enabled option. Answers whether the
/// selection changed.
pub(crate) fn initialize_one(state: &mut MountedUIInstance, select: u32) -> bool {
    let selection = {
        let view = state.view();
        let options = options(view, select);
        let mut selected: Vec<_> = options
            .iter()
            .copied()
            .filter(|&node| view.value(node, "selected").is_some_and(|value| value != "false"))
            .collect();
        if mode(view, select) == UISelectionMode::Single {
            if selected.is_empty() {
                selected.extend(options.iter().copied().find(|&node| !is_option_disabled(view, node)));
            } else {
                selected = selected.last().copied().into_iter().collect();
            }
        }
        MountedSelection {
            index: None,
            keys: selected.into_iter().map(|node| key(view, node)).collect(),
        }
    };
    state
        .live_node_mut(select)
        .is_some_and(|mut live| live.set_selection(selection))
}

/// Sync a select's displayed label, `<selectedcontent>`, and semantics after
/// any of its live options changed label or text.
pub(crate) fn sync_display(state: &mut MountedUIInstance, select: u32) {
    if let Some(content) = selected_content(state.view(), select) {
        let label = selected_label(state.view(), select);
        if let Some(mut live) = state.live_node_mut(content) {
            let _ = live.write_text(&label);
        }
    }
    if let Some(mut live) = state.live_node_mut(select) {
        live.mark_dirty(DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY | DirtyFlags::SEMANTICS_DIRTY);
    }
}

/// Reconcile a select's selection, active cursor, and displayed label against
/// its current live option children after options were added, removed,
/// reordered, or had their keys or disabled state changed.
///
/// Follows the web `<select>` selectedness model:
/// - Surviving selected keys are kept and their index recomputed.
/// - For a single select whose selected option disappeared, fall back to the
///   first non-disabled option remaining (or none if none exist).
/// - For a single select that previously had no enabled options and now does,
///   select the last option carrying `selected` or else the first non-disabled
///   option.
/// - For a multiple select, only surviving keys remain selected.
pub(crate) fn reconcile_options(state: &mut MountedUIInstance, select: u32, had_enabled: bool) {
    let next_keys = {
        let view = state.view();
        let current = options(view, select);
        let keys: Vec<_> = current.iter().map(|&option| key(view, option)).collect();
        let prev = state.selection_at(select);
        let surviving: Vec<_> = prev
            .keys
            .iter()
            .filter(|selected| keys.contains(selected))
            .cloned()
            .collect();
        match mode(view, select) {
            UISelectionMode::Single => {
                if let Some(first) = surviving.into_iter().next() {
                    vec![first]
                } else if !prev.keys.is_empty() {
                    current
                        .iter()
                        .copied()
                        .find(|&option| !is_option_disabled(view, option))
                        .map(|option| vec![key(view, option)])
                        .unwrap_or_default()
                } else if !had_enabled {
                    let chosen = current
                        .iter()
                        .copied()
                        .rfind(|&option| view.value(option, "selected").is_some_and(|value| value != "false"))
                        .or_else(|| {
                            current
                                .iter()
                                .copied()
                                .find(|&option| !is_option_disabled(view, option))
                        });
                    chosen.map(|option| vec![key(view, option)]).unwrap_or_default()
                } else {
                    Vec::new()
                }
            }
            UISelectionMode::Multiple => surviving,
            UISelectionMode::None => Vec::new(),
        }
    };
    if let Some(mut live) = state.live_node_mut(select) {
        live.set_selection(MountedSelection {
            index: None,
            keys: next_keys,
        });
    }
    reconcile_active(state, select);
    sync_display(state, select);
}

/// Drop or relocate a select's provisional active cursor when the option it
/// pointed to is no longer eligible.
pub(crate) fn reconcile_active(state: &mut MountedUIInstance, select: u32) {
    let view = state.view();
    let Some(active_key) = view
        .live_node(select)
        .and_then(|live| live.state().select.active.clone())
    else {
        return;
    };
    let eligible = eligible(view, select);
    if eligible.iter().any(|&option| key(view, option) == active_key) {
        return;
    }
    let replacement = is_open(view, select)
        .then(|| {
            eligible
                .iter()
                .copied()
                .find(|&option| view.is_selected(option))
                .or_else(|| eligible.first().copied())
        })
        .flatten();
    set_active(state, select, replacement);
}

pub fn has_enabled_option(view: MountedDom<'_>, select: u32) -> bool {
    options(view, select)
        .into_iter()
        .any(|option| !is_option_disabled(view, option))
}

pub fn choose(state: &mut MountedUIInstance, select: u32, option: u32) -> bool {
    if is_option_disabled(state.view(), option) || super::is_within_disabled_control(state.view(), select) {
        return false;
    }
    let key = key(state.view(), option);
    let mut selected = state.selection_at(select).keys.clone();
    if mode(state.view(), select) == UISelectionMode::Multiple {
        if let Some(at) = selected.iter().position(|known| known == &key) {
            selected.remove(at);
        } else {
            selected.push(key);
        }
    } else {
        selected = vec![key];
    }
    state.live_node_mut(select).is_some_and(|mut live| {
        live.set_selection(MountedSelection {
            index: None,
            keys: selected,
        })
    })
}

pub fn is_open(view: MountedDom<'_>, select: u32) -> bool {
    popup(view, select).is_some_and(|popup| view.is_open_popup(popup))
}

pub fn is_active(view: MountedDom<'_>, option: u32) -> bool {
    option_owner(view, option).is_some_and(|select| {
        is_open(view, select)
            && view
                .live_node(select)
                .is_some_and(|live| live.state().select.active.as_ref() == Some(&key(view, option)))
    })
}

pub fn set_active(state: &mut MountedUIInstance, select: u32, option: Option<u32>) {
    let active = option.map(|option| key(state.view(), option));
    {
        let Some(mut live) = state.live_node_mut(select) else {
            return;
        };
        if live.state().select.active == active {
            return;
        }
        live.select_mut().active = active;
    }
    for option in options(state.view(), select) {
        if let Some(mut live) = state.live_node_mut(option) {
            live.mark_dirty(DirtyFlags::STYLE_DIRTY);
        }
    }
}

/// Append the arrow a select draws at its end, its `::picker-icon`: in the
/// colour that part gives it, and not at all under `content: none`.
pub(crate) fn append_parts(
    geometry: &mut crate::geometry_cache::NodeGeometry,
    view: MountedDom<'_>,
    select: u32,
    layout: &acacia_core::Rect,
    opacity: f32,
) {
    let icon = view
        .parts
        .get(select, PseudoElement::PickerIcon)
        .unwrap_or(view.style(select));
    if matches!(icon.content, GeneratedContent::None) {
        return;
    }
    let color = crate::systems::geometry::linear_rgba(icon.color, opacity);
    for step in 0..3 {
        let width = 6.0 - 2.0 * step as f32;
        geometry.control_rects.push(acacia_ui_paint::UIRectInstance::solid(
            [
                layout.x + layout.width - 8.0 - width * 0.5,
                layout.y + layout.height * 0.5 - 1.5 + step as f32,
            ],
            [width, 1.0],
            color,
        ));
    }
}

/// The side of an option's checkmark, in the checkmark's font size.
const CHECKMARK_SIZE: f32 = 0.6;
/// The space between the checkmark and the option's content, in the
/// checkmark's font size.
const CHECKMARK_GAP: f32 = 0.25;

/// Append the `::checkmark` of a selected option whose select is
/// `appearance: base-select`: a tick in the start padding of the option, in
/// the colour that part gives it, and not at all under `content: none`.
pub(crate) fn append_checkmark(
    geometry: &mut crate::geometry_cache::NodeGeometry,
    view: MountedDom<'_>,
    option: u32,
    content: &acacia_core::Rect,
    opacity: f32,
) {
    let Some(select) = option_owner(view, option) else {
        return;
    };
    if view.style(select).appearance != Appearance::BaseSelect || !view.is_selected(option) {
        return;
    }
    let own = view.style(option);
    let style = view.parts.get(option, PseudoElement::Checkmark).unwrap_or(own);
    if matches!(style.content, GeneratedContent::None) {
        return;
    }
    let size = (style.font_size * CHECKMARK_SIZE).round().max(6.0);
    let line = view.line_height(own, own.font_size);
    let left = content.x - style.font_size * CHECKMARK_GAP - size;
    let top = content.y + ((line - size) * 0.5).round();
    let color = crate::systems::geometry::linear_rgba(style.color, opacity);
    // Two strokes, as fractions of the mark's box: down to the elbow, then up
    // to the far corner. Each is drawn as a run of two-pixel squares.
    let strokes: [([f32; 2], [f32; 2]); 2] = [([0.0, 0.55], [0.35, 0.9]), ([0.35, 0.9], [1.0, 0.1])];
    for (from, to) in strokes {
        let steps = ((to[0] - from[0]).abs().max((to[1] - from[1]).abs()) * size).ceil() as u32;
        for step in 0..=steps {
            let along = step as f32 / steps.max(1) as f32;
            let x = left + (from[0] + (to[0] - from[0]) * along) * size;
            let y = top + (from[1] + (to[1] - from[1]) * along) * size;
            geometry.control_rects.push(acacia_ui_paint::UIRectInstance::solid(
                [x - 1.0, y - 1.0],
                [2.0, 2.0],
                color,
            ));
        }
    }
}
