//! The canonical selection and immutable option projection of a select.

use acacia_ui_api::{SELECTION_MODE_ATTRIBUTE, UiCommandError, UiSelectionMode};
use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::{Appearance, GeneratedContent, PseudoElement};

use crate::mounted::{MountedDom, MountedSelection, MountedUiInstance, UiSelectionKey};

#[derive(Clone, Debug, Default)]
pub struct SelectInteraction {
    pub active: Option<UiSelectionKey>,
    pub prefix: String,
    pub typed_at: f64,
    /// The OS picker this select has up, as the window and the context
    /// request it was opened with, until its answer is applied.
    pub native_menu: Option<(acacia_window::WindowId, acacia_window::WindowContextMenuId)>,
}

pub fn is_select(view: MountedDom<'_>, node: u32) -> bool {
    view.node(node).tag == "select"
}

pub fn mode(view: MountedDom<'_>, node: u32) -> UiSelectionMode {
    UiSelectionMode::for_element(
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

pub fn option_owner(view: MountedDom<'_>, option: u32) -> Option<u32> {
    if view.node(option).tag != "option" {
        return None;
    }
    popup_owner(view, view.parent(option)?)
}

pub fn options(view: MountedDom<'_>, select: u32) -> Vec<u32> {
    popup(view, select)
        .map(|popup| {
            view.children(popup)
                .iter()
                .copied()
                .filter(|&node| view.node(node).tag == "option")
                .collect()
        })
        .unwrap_or_default()
}

pub fn key(view: MountedDom<'_>, option: u32) -> UiSelectionKey {
    view.live_node(option)
        .and_then(|live| live.state().item_key.clone())
        .unwrap_or_else(|| {
            UiSelectionKey::Text(
                view.value(option, "value")
                    .map(str::to_owned)
                    .unwrap_or_else(|| label(view, option)),
            )
        })
}

pub fn eligible(view: MountedDom<'_>, select: u32) -> Vec<u32> {
    options(view, select)
        .into_iter()
        .filter(|&option| {
            !view.is_disabled(option)
                && view.is_visible(option)
                && view.style(option).display != acacia_ui_style::Display::None
                && view.style(option).visibility != acacia_ui_style::Visibility::Hidden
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
) -> Result<MountedSelection, UiCommandError> {
    let options = options(view, select);
    let keys: Vec<_> = options.iter().map(|&option| key(view, option)).collect();
    if keys.iter().enumerate().any(|(at, key)| keys[at + 1..].contains(key)) {
        return Err(UiCommandError::WrongValueKind);
    }
    match mode(view, select) {
        UiSelectionMode::Single => {
            if selection.keys.len() > 1 {
                return Err(UiCommandError::WrongValueKind);
            }
            let position = match selection.keys.first() {
                Some(key) => Some(
                    keys.iter()
                        .position(|known| known == key)
                        .ok_or(UiCommandError::WrongValueKind)?,
                ),
                None => selection
                    .index
                    .map(|index| {
                        usize::try_from(index)
                            .ok()
                            .filter(|&index| index < keys.len())
                            .ok_or(UiCommandError::WrongValueKind)
                    })
                    .transpose()?,
            };
            Ok(MountedSelection {
                index: position.map(|at| at as i64),
                keys: position.map(|at| vec![keys[at].clone()]).unwrap_or_default(),
            })
        }
        UiSelectionMode::Multiple => {
            if selection.index.is_some()
                || selection
                    .keys
                    .iter()
                    .enumerate()
                    .any(|(at, key)| !keys.contains(key) || selection.keys[at + 1..].contains(key))
            {
                return Err(UiCommandError::WrongValueKind);
            }
            Ok(selection)
        }
        UiSelectionMode::None => Err(UiCommandError::PropertyNotWritable),
    }
}

pub fn initialize(state: &mut MountedUiInstance) {
    let mut cursor = 0u32;
    while let Some(select) = state.next_live_index(cursor) {
        cursor = select + 1;
        if !is_select(state.view(), select) {
            continue;
        }
        initialize_one(state, select);
    }
}

pub(crate) fn initialize_one(state: &mut MountedUiInstance, select: u32) {
    let selection = {
        let view = state.view();
        let options = options(view, select);
        let mut selected: Vec<_> = options
            .iter()
            .copied()
            .filter(|&node| view.value(node, "selected").is_some_and(|value| value != "false"))
            .collect();
        if mode(view, select) == UiSelectionMode::Single {
            if selected.is_empty() {
                selected.extend(options.iter().copied().find(|&node| !view.is_disabled(node)));
            } else {
                selected = selected.last().copied().into_iter().collect();
            }
        }
        MountedSelection {
            index: None,
            keys: selected.into_iter().map(|node| key(view, node)).collect(),
        }
    };
    if let Some(mut live) = state.live_node_mut(select) {
        live.set_selection(selection);
    }
}

pub fn choose(state: &mut MountedUiInstance, select: u32, option: u32) -> bool {
    if state.is_disabled(option) || super::is_within_disabled_control(state.view(), select) {
        return false;
    }
    let key = key(state.view(), option);
    let mut selected = state.selection_at(select).keys.clone();
    if mode(state.view(), select) == UiSelectionMode::Multiple {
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

pub fn set_active(state: &mut MountedUiInstance, select: u32, option: Option<u32>) {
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
        geometry.control_rects.push(acacia_ui_paint::UiRectInstance::solid(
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
    let line = own.line_height.resolve(own.font_size);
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
            geometry.control_rects.push(acacia_ui_paint::UiRectInstance::solid(
                [x - 1.0, y - 1.0],
                [2.0, 2.0],
                color,
            ));
        }
    }
}
