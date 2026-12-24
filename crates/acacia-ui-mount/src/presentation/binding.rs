//! The binding surface of one mounted instance.

use acacia_core::{AssetId, Entity};
use acacia_ecs::World;
use acacia_ui_api::{SELECTION_MODE_ATTRIBUTE, UIBindingId, UICommandError, UIPropertyId, UISelectionMode};
use acacia_ui_core::node_document::{UIBindingKind, UIBindingTarget, binding_selection_mode};
use acacia_value::{Value, ValueShape};

use super::value::set_enabled_at;
use crate::MountedUIInstance;
use crate::components::{UICanvasBindings, UIElement};
use crate::ecs_dom::UIWorldViews;
use crate::mounted::{MountedSelection, UISelectionKey};
use crate::systems::controls::field_edit::sync_committed_baseline;
use crate::systems::controls::{ControlKind, control_kind, set_checked, set_control_value};

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum UIBindingValue {
    Value(Value),
    CollectionKey(UISelectionKey),
    CollectionKeys(Vec<UISelectionKey>),
}

impl UIBindingValue {
    pub const fn boolean(value: bool) -> Self {
        Self::Value(Value::Bool(value))
    }

    pub const fn integer(value: i64) -> Self {
        Self::Value(Value::Int(value))
    }

    pub const fn number(value: f64) -> Self {
        Self::Value(Value::Float(value))
    }

    pub const fn text(value: String) -> Self {
        Self::Value(Value::String(value))
    }

    pub const fn asset(value: AssetId) -> Self {
        Self::Value(Value::Asset(value))
    }

    pub const fn as_value(&self) -> Option<&Value> {
        match self {
            Self::Value(value) => Some(value),
            Self::CollectionKey(_) | Self::CollectionKeys(_) => None,
        }
    }

    pub const fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Value(Value::Bool(value)) => Some(*value),
            _ => None,
        }
    }

    pub const fn as_int(&self) -> Option<i64> {
        match self {
            Self::Value(Value::Int(value)) => Some(*value),
            _ => None,
        }
    }

    pub const fn as_number(&self) -> Option<f64> {
        match self {
            Self::Value(Value::Float(value)) => Some(*value),
            _ => None,
        }
    }

    pub fn as_text(&self) -> Option<&str> {
        match self {
            Self::Value(Value::String(text)) => Some(text.as_str()),
            _ => None,
        }
    }

    pub const fn as_asset(&self) -> Option<AssetId> {
        match self {
            Self::Value(Value::Asset(asset)) => Some(*asset),
            _ => None,
        }
    }

    pub fn value_shape(&self) -> ValueShape {
        match self {
            Self::Value(value) => value.shape(),
            Self::CollectionKey(key) => key.value_shape(),
            Self::CollectionKeys(_) => ValueShape::List,
        }
    }

    pub fn kind(&self) -> Option<UIBindingKind> {
        match self {
            Self::Value(Value::Bool(_)) => Some(UIBindingKind::Boolean),
            Self::Value(Value::Int(_)) => Some(UIBindingKind::Integer),
            Self::Value(Value::Float(_)) => Some(UIBindingKind::Number),
            Self::Value(Value::String(_)) => Some(UIBindingKind::Text),
            Self::Value(Value::Asset(_)) => Some(UIBindingKind::Asset),
            Self::Value(_) => None,
            Self::CollectionKey(_) => Some(UIBindingKind::CollectionKey),
            Self::CollectionKeys(_) => Some(UIBindingKind::CollectionKeys),
        }
    }

    /// Whether a slot or field of `kind` can hold this value.
    pub(crate) fn check_as(&self, kind: UIBindingKind) -> Result<(), UICommandError> {
        if self.kind() != Some(kind) {
            return Err(UICommandError::WrongValueKind);
        }
        let refused = match self {
            Self::Value(Value::Float(value)) => !value.is_finite(),
            Self::Value(Value::Int(value)) => *value < 0,
            Self::Value(Value::Bool(_) | Value::String(_) | Value::Asset(_)) | Self::CollectionKey(_) => false,
            Self::Value(_) => true,
            Self::CollectionKeys(keys) => keys
                .iter()
                .enumerate()
                .any(|(position, key)| keys[position + 1..].contains(key)),
        };
        if refused {
            return Err(UICommandError::WrongValueKind);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct UIBindingWrite {
    pub binding: UIBindingId,
    pub value: UIBindingValue,
}

pub fn presentation_binding(
    state: &MountedUIInstance,
    binding: UIBindingId,
) -> Result<Option<UIBindingValue>, UICommandError> {
    let (slot, _) = state
        .declarations
        .binding_slot(binding)
        .ok_or(UICommandError::UnknownBinding)?;
    Ok(state.bindings[slot as usize].clone())
}

pub fn set_presentation_binding(
    world: &mut World,
    state: &mut MountedUIInstance,
    binding: UIBindingId,
    value: UIBindingValue,
) -> Result<bool, UICommandError> {
    let slot = validate(world, state, binding, &value)?;
    Ok(commit(world, state, slot, value))
}

pub fn apply_presentation_bindings(
    world: &mut World,
    state: &mut MountedUIInstance,
    updates: &[UIBindingWrite],
) -> Result<bool, UICommandError> {
    let mut staged: Vec<(u32, UIBindingValue)> = Vec::with_capacity(updates.len());
    for update in updates {
        let slot = validate(world, state, update.binding, &update.value)?;
        match staged.iter_mut().find(|(known, _)| *known == slot) {
            Some(entry) => entry.1 = update.value.clone(),
            None => staged.push((slot, update.value.clone())),
        }
    }
    staged.sort_by_key(|(slot, _)| *slot);
    let mut changed = false;
    for (slot, value) in staged {
        changed |= commit(world, state, slot, value);
    }
    Ok(changed)
}

pub(crate) fn validate_slot(
    world: &World,
    state: &MountedUIInstance,
    slot: u32,
    value: &UIBindingValue,
) -> Result<(), UICommandError> {
    let Some(declared) = state.declarations.binding_slots.get(slot as usize) else {
        return Err(UICommandError::UnknownBinding);
    };
    value.check_as(declared.kind)?;
    check_bound(world, state, slot, value)
}

/// Whether every element `slot` drives takes `value` as it stands.
fn check_bound(
    world: &World,
    state: &MountedUIInstance,
    slot: u32,
    value: &UIBindingValue,
) -> Result<(), UICommandError> {
    for bound in state.bindings_of(slot) {
        writable(world, state, bound.element, bound.target)?;
        if let UIBindingTarget::Property(property) = bound.target {
            state.validate_selection_binding(world, bound.element, property, value)?;
        }
    }
    Ok(())
}

fn validate(
    world: &World,
    state: &MountedUIInstance,
    binding: UIBindingId,
    value: &UIBindingValue,
) -> Result<u32, UICommandError> {
    let slot = state.declarations.check_binding(binding, value)?;
    check_bound(world, state, slot, value)?;
    Ok(slot)
}

pub fn writable(
    world: &World,
    state: &MountedUIInstance,
    element: Entity,
    target: UIBindingTarget,
) -> Result<(), UICommandError> {
    if state.resolve(world, element).is_err() {
        return Err(UICommandError::UnknownElement);
    }
    let Some(el) = world.get::<UIElement>(element) else {
        return Err(UICommandError::PropertyNotWritable);
    };
    let property = match target {
        UIBindingTarget::Property(property) => property,
        UIBindingTarget::CustomProperty { declaration } => {
            let offered = el
                .authored_inline_style
                .get(declaration as usize)
                .is_some_and(|decl| decl.value.custom_property().is_some());
            return offered.then_some(()).ok_or(UICommandError::PropertyNotWritable);
        }
    };
    let views = UIWorldViews::new(world);
    let view = views.tree(state);
    let control = control_kind(view, element);
    let writes_text = match property {
        UIPropertyId::TEXT => true,
        UIPropertyId::VALUE => control == Some(ControlKind::TextInput),
        _ => false,
    };
    if writes_text {
        return state
            .text_slot_of(element)
            .map(|_| ())
            .ok_or(UICommandError::TopologyMutation);
    }
    let offered = match property {
        UIPropertyId::TEXT => true,
        UIPropertyId::VALUE => {
            matches!(control, Some(ControlKind::Slider | ControlKind::SplitView))
                || crate::systems::controls::progress::is_progress(view, element)
                || crate::systems::controls::picker::picks_for(view, element)
        }
        UIPropertyId::VALUE_AS_NUMBER => super::value_number::offers_value_as_number(view, element),
        UIPropertyId::CHECKED => control.is_some_and(ControlKind::is_two_state),
        UIPropertyId::READ_ONLY | UIPropertyId::INPUT_MODE => control == Some(ControlKind::TextInput),
        UIPropertyId::EXPANDED => matches!(el.tag.as_str(), "details" | "acacia-split-view"),
        UIPropertyId::IMAGE => el.tag == "img",
        UIPropertyId::PATH_DATA | UIPropertyId::STROKE_WIDTH => el.tag == "path",
        UIPropertyId::HIDDEN | UIPropertyId::ENABLED | UIPropertyId::KEY_CLAIMS | UIPropertyId::CLASS => true,
        UIPropertyId::SELECTED_INDEX | UIPropertyId::SELECTED_KEY | UIPropertyId::SELECTED_KEYS => {
            selection_mode(world, state, element) == binding_selection_mode(property)
        }
        _ => false,
    };
    offered.then_some(()).ok_or(UICommandError::PropertyNotWritable)
}

fn selection_mode(world: &World, state: &MountedUIInstance, element: Entity) -> UISelectionMode {
    let views = UIWorldViews::new(world);
    let tree = views.tree(state);
    UISelectionMode::for_element(
        tree.tag(element),
        tree.value(element, SELECTION_MODE_ATTRIBUTE),
        tree.value(element, "multiple"),
    )
}

pub(crate) fn invert_boolean(value: &UIBindingValue) -> UIBindingValue {
    match value {
        UIBindingValue::Value(Value::Bool(flag)) => UIBindingValue::boolean(!flag),
        other => other.clone(),
    }
}

fn commit(world: &mut World, state: &mut MountedUIInstance, slot: u32, value: UIBindingValue) -> bool {
    let differs = world.get::<UICanvasBindings>(state.canvas).is_some_and(|bindings| {
        bindings
            .values
            .get(slot as usize)
            .is_some_and(|current| current.as_ref() != Some(&value))
    });
    if differs
        && let Some(mut bindings) = world.get_component_mut::<UICanvasBindings>(state.canvas)
        && let Some(entry) = bindings.values.get_mut(slot as usize)
    {
        *entry = Some(value.clone());
    }
    apply_slot_value(world, state, slot, value)
}

/// Apply one validated binding slot value strictly through the element write
/// API and record it as the last-applied snapshot.
pub(crate) fn apply_slot_value(
    world: &mut World,
    state: &mut MountedUIInstance,
    slot: u32,
    value: UIBindingValue,
) -> bool {
    let previous = state.bindings[slot as usize].take();
    let bound: Vec<(Entity, UIBindingTarget, bool)> = state
        .bindings_of(slot)
        .map(|binding| (binding.element, binding.target, binding.inverted))
        .collect();
    let inverted_value = invert_boolean(&value);
    let mut changed = false;
    for (element, target, inverted) in bound {
        let driven = if inverted { &inverted_value } else { &value };
        changed |= drive(world, state, element, target, driven, previous.as_ref());
    }
    if previous.as_ref() != Some(&value) {
        state.presentation_revision += 1;
    }
    state.bindings[slot as usize] = Some(value);
    changed
}

pub fn drive(
    world: &mut World,
    state: &mut MountedUIInstance,
    element: Entity,
    target: UIBindingTarget,
    value: &UIBindingValue,
    previous: Option<&UIBindingValue>,
) -> bool {
    let property = match target {
        UIBindingTarget::Property(property) => property,
        UIBindingTarget::CustomProperty { declaration } => {
            return match value {
                UIBindingValue::Value(Value::Float(number)) => {
                    state.write_bound_custom_property(world, element, declaration, *number)
                }
                _ => false,
            };
        }
    };
    let picks_for = matches!(
        (property, value),
        (UIPropertyId::VALUE, UIBindingValue::Value(Value::String(_)))
    ) && {
        let views = UIWorldViews::new(world);
        crate::systems::controls::picker::picks_for(views.tree(state), element)
    };
    match (property, value) {
        (UIPropertyId::KEY_CLAIMS, UIBindingValue::Value(Value::String(keys))) => {
            state.set_value_slot(world, element, "acacia-key-claims", keys)
        }
        (UIPropertyId::PATH_DATA, UIBindingValue::Value(Value::String(data))) => {
            state.set_value_slot(world, element, "d", data)
        }
        (UIPropertyId::STROKE_WIDTH, UIBindingValue::Value(Value::Float(width))) => {
            let text = width.to_string();
            state.set_value_slot(world, element, "stroke-width", &text)
        }
        (UIPropertyId::VALUE, UIBindingValue::Value(Value::String(text))) if picks_for => {
            crate::systems::controls::picker::set_value(world, state, element, text)
        }
        (UIPropertyId::TEXT | UIPropertyId::VALUE, UIBindingValue::Value(Value::String(text))) => {
            if let Some(typed) = state.typed_field.as_mut().filter(|typed| typed.control == element) {
                typed.bound = Some(text.clone());
                return false;
            }
            let changed = state.write_text_slot(world, element, text).unwrap_or(false);
            sync_committed_baseline(world, state, element);
            changed
        }
        (UIPropertyId::EXPANDED, UIBindingValue::Value(Value::Bool(expanded))) => {
            crate::systems::controls::panels::set_expanded(world, state, element, *expanded)
        }
        (UIPropertyId::VALUE, UIBindingValue::Value(Value::Float(number))) => {
            let value = number.clamp(f64::from(f32::MIN), f64::from(f32::MAX)) as f32;
            let changed = set_control_value(world, state, element, value).is_some();
            sync_committed_baseline(world, state, element);
            changed
        }
        (UIPropertyId::VALUE_AS_NUMBER, UIBindingValue::Value(Value::Float(number))) => {
            super::value_number::set_value_as_number_at(world, state, element, Some(*number))
        }
        (UIPropertyId::CHECKED, UIBindingValue::Value(Value::Bool(checked))) => {
            set_checked(world, state, element, *checked)
        }
        (UIPropertyId::HIDDEN, UIBindingValue::Value(Value::Bool(hidden))) => {
            state.set_hidden_slot(world, element, *hidden)
        }
        (UIPropertyId::ENABLED, UIBindingValue::Value(Value::Bool(enabled))) => {
            set_enabled_at(world, state, element, *enabled)
        }
        (UIPropertyId::READ_ONLY, UIBindingValue::Value(Value::Bool(read_only))) => {
            let text = if *read_only { "true" } else { "false" };
            state.set_value_slot(world, element, "readonly", text)
        }
        (UIPropertyId::INPUT_MODE, UIBindingValue::Value(Value::String(mode))) => {
            state.set_value_slot(world, element, "inputmode", mode)
        }
        (UIPropertyId::SELECTED_INDEX, UIBindingValue::Value(Value::Int(index))) => state.set_selection_slot(
            world,
            element,
            MountedSelection {
                index: Some(*index),
                keys: Vec::new(),
            },
        ),
        (UIPropertyId::SELECTED_KEY, UIBindingValue::CollectionKey(key)) => state.set_selection_slot(
            world,
            element,
            MountedSelection {
                index: None,
                keys: vec![key.clone()],
            },
        ),
        (UIPropertyId::SELECTED_KEYS, UIBindingValue::CollectionKeys(keys)) => state.set_selection_slot(
            world,
            element,
            MountedSelection {
                index: None,
                keys: keys.clone(),
            },
        ),
        (UIPropertyId::IMAGE, UIBindingValue::Value(Value::Asset(asset))) => {
            let text = asset.to_string();
            state.set_value_slot(world, element, IMAGE_SOURCE_ATTRIBUTE, &text)
        }
        (UIPropertyId::CLASS, UIBindingValue::Value(Value::String(class_name))) => {
            set_bound_class(world, state, element, class_name, previous)
        }
        _ => false,
    }
}

const IMAGE_SOURCE_ATTRIBUTE: &str = "src";

fn set_bound_class(
    world: &mut World,
    state: &mut MountedUIInstance,
    element: Entity,
    class_name: &str,
    previous: Option<&UIBindingValue>,
) -> bool {
    let mut changed = false;
    if let Some(worn) = previous.and_then(UIBindingValue::as_text)
        && worn != class_name
    {
        for token in worn.split_ascii_whitespace() {
            if !class_name.split_ascii_whitespace().any(|next| next == token) {
                changed |= state.write_class_slot(world, element, token, false);
            }
        }
    }
    for token in class_name.split_ascii_whitespace() {
        changed |= state.write_class_slot(world, element, token, true);
    }
    changed
}
