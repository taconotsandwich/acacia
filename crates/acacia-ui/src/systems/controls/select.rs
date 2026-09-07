//! The canonical selection and immutable option projection of a select.

use acacia_ui_api::{UiCommandError, UiSelectionMode, SELECTION_MODE_ATTRIBUTE};
use acacia_ui_layout::DirtyFlags;

use crate::mounted::{MountedDom, MountedSelection, MountedUiInstance, UiSelectionKey};

#[derive(Clone, Debug, Default)]
pub(crate) struct SelectInteraction {
    pub(crate) active: Option<UiSelectionKey>,
    pub(crate) prefix: String,
    pub(crate) typed_at: f64,
}

pub(crate) fn is_select(view: MountedDom<'_>, node: u32) -> bool {
    view.node(node).tag == "select"
}

pub(crate) fn mode(view: MountedDom<'_>, node: u32) -> UiSelectionMode {
    UiSelectionMode::for_element(
        &view.node(node).tag,
        view.value(node, SELECTION_MODE_ATTRIBUTE),
        view.value(node, "multiple"),
    )
}

pub(crate) fn popup(view: MountedDom<'_>, select: u32) -> Option<u32> {
    is_select(view, select)
        .then(|| {
            view.children(select)
                .iter()
                .copied()
                .find(|&node| view.node(node).tag == "context-menu")
        })
        .flatten()
}

pub(crate) fn popup_owner(view: MountedDom<'_>, popup: u32) -> Option<u32> {
    let parent = view.parent(popup)?;
    is_select(view, parent).then_some(parent)
}

pub(crate) fn option_owner(view: MountedDom<'_>, option: u32) -> Option<u32> {
    if view.node(option).tag != "option" {
        return None;
    }
    popup_owner(view, view.parent(option)?)
}

pub(crate) fn options(view: MountedDom<'_>, select: u32) -> Vec<u32> {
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

pub(crate) fn key(view: MountedDom<'_>, option: u32) -> UiSelectionKey {
    view.nodes[option as usize]
        .item_key
        .clone()
        .unwrap_or_else(|| {
            UiSelectionKey::Text(
                view.value(option, "value")
                    .map(str::to_owned)
                    .unwrap_or_else(|| label(view, option)),
            )
        })
}

pub(crate) fn eligible(view: MountedDom<'_>, select: u32) -> Vec<u32> {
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

pub(crate) fn label(view: MountedDom<'_>, option: u32) -> String {
    view.value(option, "label")
        .map(str::to_owned)
        .unwrap_or_else(|| view.direct_text_content(option).unwrap_or_default())
}

pub(crate) fn display(view: MountedDom<'_>, select: u32) -> String {
    let labels: Vec<String> = options(view, select)
        .into_iter()
        .filter(|&option| view.selection(select).keys.contains(&key(view, option)))
        .map(|option| label(view, option))
        .collect();
    if labels.is_empty() {
        view.value(select, "placeholder")
            .unwrap_or_default()
            .to_owned()
    } else {
        labels.join(", ")
    }
}

/// Resolve the two public single-selection facets into one record. Invalid
/// keys and positions leave the control untouched on every write surface.
pub(crate) fn normalize(
    view: MountedDom<'_>,
    select: u32,
    selection: MountedSelection,
) -> Result<MountedSelection, UiCommandError> {
    let options = options(view, select);
    let keys: Vec<_> = options.iter().map(|&option| key(view, option)).collect();
    if keys
        .iter()
        .enumerate()
        .any(|(at, key)| keys[at + 1..].contains(key))
    {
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
                keys: position
                    .map(|at| vec![keys[at].clone()])
                    .unwrap_or_default(),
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

pub(crate) fn validate_binding(
    view: MountedDom<'_>,
    select: u32,
    target: acacia_ui_core::CompiledBindingTarget,
    value: &crate::presentation::UiBindingValue,
) -> Result<(), UiCommandError> {
    use crate::presentation::UiBindingValue as Value;
    use acacia_ui_core::CompiledBindingTarget as Target;
    let selection = match (target, value) {
        (Target::SelectedIndex, Value::Integer(index)) => MountedSelection {
            index: Some(*index),
            keys: Vec::new(),
        },
        (Target::SelectedKey, Value::CollectionKey(key)) => MountedSelection {
            index: None,
            keys: vec![key.clone()],
        },
        (Target::SelectedKeys, Value::CollectionKeys(keys)) => MountedSelection {
            index: None,
            keys: keys.clone(),
        },
        _ => return Ok(()),
    };
    normalize(view, select, selection).map(|_| ())
}

pub(crate) fn initialize(state: &mut MountedUiInstance) {
    for select in 0..state.node_count() as u32 {
        if !is_select(state.view(), select) {
            continue;
        }
        initialize_one(state, select);
    }
}

pub(crate) fn initialize_one(state: &mut MountedUiInstance, select: u32) {
    let view = state.view();
    let options = options(view, select);
    let mut selected: Vec<_> = options
        .iter()
        .copied()
        .filter(|&node| {
            view.value(node, "selected")
                .is_some_and(|value| value != "false")
        })
        .collect();
    if mode(view, select) == UiSelectionMode::Single {
        if selected.is_empty() {
            selected.extend(
                options
                    .iter()
                    .copied()
                    .find(|&node| !view.is_disabled(node)),
            );
        } else {
            selected = selected.last().copied().into_iter().collect();
        }
    }
    let selection = MountedSelection {
        index: None,
        keys: selected.into_iter().map(|node| key(view, node)).collect(),
    };
    state.set_selection_at(select, selection);
}

pub(crate) fn choose(state: &mut MountedUiInstance, select: u32, option: u32) -> bool {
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
    state.set_selection_at(
        select,
        MountedSelection {
            index: None,
            keys: selected,
        },
    )
}

pub(crate) fn is_active(view: MountedDom<'_>, option: u32) -> bool {
    option_owner(view, option).is_some_and(|select| {
        popup(view, select).is_some_and(|popup| view.is_open_popup(popup))
            && view.nodes[select as usize].select.active.as_ref() == Some(&key(view, option))
    })
}

pub(crate) fn set_active(state: &mut MountedUiInstance, select: u32, option: Option<u32>) {
    let active = option.map(|option| key(state.view(), option));
    if state.nodes[select as usize].select.active == active {
        return;
    }
    state.nodes[select as usize].select.active = active;
    for option in options(state.view(), select) {
        state.mark_dirty(option, DirtyFlags::STYLE_DIRTY);
    }
}

pub(crate) fn append_parts(
    geometry: &mut crate::geometry_cache::NodeGeometry,
    view: MountedDom<'_>,
    select: u32,
    layout: &acacia_ui_layout::LayoutResult,
    opacity: f32,
) {
    let color = view.style(select).color;
    let color = [color.r, color.g, color.b, color.a * opacity];
    for step in 0..3 {
        let width = 6.0 - 2.0 * step as f32;
        geometry
            .control_rects
            .push(acacia_ui_paint::UiRectInstance::solid(
                [
                    layout.x + layout.width - 8.0 - width * 0.5,
                    layout.y + layout.height * 0.5 - 1.5 + step as f32,
                ],
                [width, 1.0],
                color,
            ));
    }
}
