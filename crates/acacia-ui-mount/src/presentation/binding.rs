//! The binding surface of one mounted instance.
//!
//! A binding slot is a name the document was authored against and a kind the
//! compiler fixed. Writing one drives every element that bound the name, in one
//! transaction: every update is checked against the mounted document first, and
//! only then is any of it applied, so a batch either lands whole or changes
//! nothing at all. Nothing here reads an authored attribute or parses a value
//! string -- the compiler already decided what each slot carries.
//!
//! A slot holds what was last committed into it. Driving an element directly
//! through the element surface changes that element, not the slot it was bound
//! through: the slot says what the document was last told, and the element says
//! what it now shows.

use acacia_core::AssetId;
use acacia_ui_api::{SELECTION_MODE_ATTRIBUTE, UiBindingId, UiCommandError, UiPropertyId, UiSelectionMode};
use acacia_ui_core::compiled::binding_selection_mode;
use acacia_ui_core::{CompiledBindingKind, CompiledBindingTarget};
use acacia_value::{Value, ValueShape};

use super::value::set_enabled_at;
use crate::MountedUIInstance;
use crate::mounted::{MountedSelection, UISelectionKey};
use crate::systems::controls::field_edit::sync_committed_baseline;
use crate::systems::controls::{ControlKind, control_kind, set_checked, set_control_value};

/// One value a binding slot carries.
///
/// Each spelling is a distinct kind: nothing converts between them, so a value
/// that does not carry what the slot was compiled to carry is refused rather
/// than coerced into something the author did not write.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum UIBindingValue {
    /// A canonical scalar or asset value (`Bool`, `Int`, `Float`, `String`, `Asset`).
    Value(Value),
    /// One key into a collection.
    CollectionKey(UISelectionKey),
    /// Several keys into a collection, in the order they were written.
    CollectionKeys(Vec<UISelectionKey>),
}

impl UIBindingValue {
    /// A true or false state.
    pub const fn boolean(value: bool) -> Self {
        Self::Value(Value::Bool(value))
    }

    /// A whole number, such as a selected position.
    pub const fn integer(value: i64) -> Self {
        Self::Value(Value::Int(value))
    }

    /// A finite real number, such as a slider's value.
    pub const fn number(value: f64) -> Self {
        Self::Value(Value::Float(value))
    }

    /// Text.
    pub const fn text(value: String) -> Self {
        Self::Value(Value::String(value))
    }

    /// An asset, such as an image source.
    pub const fn asset(value: AssetId) -> Self {
        Self::Value(Value::Asset(value))
    }

    /// Borrow the underlying canonical [`Value`] when this binding carries a scalar or asset.
    pub const fn as_value(&self) -> Option<&Value> {
        match self {
            Self::Value(value) => Some(value),
            Self::CollectionKey(_) | Self::CollectionKeys(_) => None,
        }
    }

    /// Borrow a boolean value when present.
    pub const fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Value(Value::Bool(value)) => Some(*value),
            _ => None,
        }
    }

    /// Borrow an integer value when present.
    pub const fn as_int(&self) -> Option<i64> {
        match self {
            Self::Value(Value::Int(value)) => Some(*value),
            _ => None,
        }
    }

    /// Borrow a floating-point number value when present.
    pub const fn as_number(&self) -> Option<f64> {
        match self {
            Self::Value(Value::Float(value)) => Some(*value),
            _ => None,
        }
    }

    /// Borrow text when present.
    pub fn as_text(&self) -> Option<&str> {
        match self {
            Self::Value(Value::String(text)) => Some(text.as_str()),
            _ => None,
        }
    }

    /// Borrow an asset identifier when present.
    pub const fn as_asset(&self) -> Option<AssetId> {
        match self {
            Self::Value(Value::Asset(asset)) => Some(*asset),
            _ => None,
        }
    }

    /// Canonical `acacia-value` shape of this binding value.
    pub fn value_shape(&self) -> ValueShape {
        match self {
            Self::Value(value) => value.shape(),
            Self::CollectionKey(key) => key.value_shape(),
            Self::CollectionKeys(_) => ValueShape::List,
        }
    }

    /// The kind of slot this value may be written into, or `None` when its `Value` shape
    /// has no binding slot counterpart.
    pub fn kind(&self) -> Option<CompiledBindingKind> {
        match self {
            Self::Value(Value::Bool(_)) => Some(CompiledBindingKind::Boolean),
            Self::Value(Value::Int(_)) => Some(CompiledBindingKind::Integer),
            Self::Value(Value::Float(_)) => Some(CompiledBindingKind::Number),
            Self::Value(Value::String(_)) => Some(CompiledBindingKind::Text),
            Self::Value(Value::Asset(_)) => Some(CompiledBindingKind::Asset),
            Self::Value(_) => None,
            Self::CollectionKey(_) => Some(CompiledBindingKind::CollectionKey),
            Self::CollectionKeys(_) => Some(CompiledBindingKind::CollectionKeys),
        }
    }

    /// Why this value cannot be written at all, whatever slot it names.
    ///
    /// These are the same limits the element surface applies to the facets a
    /// binding drives, stated once so a batch is refused before it starts
    /// rather than in the middle.
    pub fn unwritable(&self) -> Option<UiCommandError> {
        let refused = match self {
            // A value that is not a number says nothing a slider can hold.
            Self::Value(Value::Float(value)) => !value.is_finite(),
            // A position before the first record is no position at all.
            Self::Value(Value::Int(value)) => *value < 0,
            Self::Value(Value::Bool(_) | Value::String(_) | Value::Asset(_)) | Self::CollectionKey(_) => false,
            Self::Value(_) => true,
            // The same key twice says one record is selected twice, which is
            // not a selection anything can hold.
            Self::CollectionKeys(keys) => keys
                .iter()
                .enumerate()
                .any(|(position, key)| keys[position + 1..].contains(key)),
        };
        refused.then_some(UiCommandError::WrongValueKind)
    }
}

/// One value written into one binding slot.
#[derive(Clone, Debug, PartialEq)]
pub struct UiBindingWrite {
    /// The slot being written.
    pub binding: UiBindingId,
    /// The value to write into it.
    pub value: UIBindingValue,
}

/// What one binding slot currently holds, or `None` when nothing has been
/// committed into it.
pub fn presentation_binding(
    state: &MountedUIInstance,
    binding: UiBindingId,
) -> Result<Option<UIBindingValue>, UiCommandError> {
    let (slot, _) = slot_of(state, binding)?;
    Ok(state.bindings[slot as usize].clone())
}

/// Write one value into one binding slot, reporting whether anything changed.
///
/// One update is one transaction: it is checked the same way a batch is and
/// answers the reason it was refused, which a batch cannot do because a batch
/// is refused as a whole.
pub fn set_presentation_binding(
    state: &mut MountedUIInstance,
    binding: UiBindingId,
    value: UIBindingValue,
) -> Result<bool, UiCommandError> {
    let slot = validate(state, binding, &value)?;
    Ok(commit(state, slot, value))
}

/// Apply `updates` as one transaction, reporting whether anything changed.
///
/// Every update is checked first; one that cannot be applied rejects the whole
/// batch, which then leaves every slot, every element and every node's damage
/// exactly as they were. A batch that names one slot twice commits the last
/// value written to it, so what an element is driven with is what the caller
/// last said and each element is damaged once.
pub fn apply_presentation_bindings(
    state: &mut MountedUIInstance,
    updates: &[UiBindingWrite],
) -> Result<bool, UiCommandError> {
    let mut staged: Vec<(u32, UIBindingValue)> = Vec::with_capacity(updates.len());
    for update in updates {
        let slot = validate(state, update.binding, &update.value).map_err(|_| UiCommandError::TransactionRejected)?;
        match staged.iter_mut().find(|(known, _)| *known == slot) {
            Some(entry) => entry.1 = update.value.clone(),
            None => staged.push((slot, update.value.clone())),
        }
    }
    // A batch is a set of slot values, not a sequence of writes: committing
    // in slot order makes the damage the same however the caller spelled it.
    staged.sort_by_key(|(slot, _)| *slot);
    let mut changed = false;
    for (slot, value) in staged {
        changed |= commit(state, slot, value);
    }
    Ok(changed)
}

/// The slot `binding` names, and what it carries.
fn slot_of(state: &MountedUIInstance, binding: UiBindingId) -> Result<(u32, CompiledBindingKind), UiCommandError> {
    state
        .binding_slot(binding)
        .map(|(index, slot)| (index, slot.kind))
        .ok_or(UiCommandError::UnknownElement)
}

/// Check that `value` may be written into the slot `binding` names right now,
/// and answer which slot that is.
///
/// Every element the slot drives is asked whether it still offers the target,
/// because an element's mode and kind are mounted state a runtime write can
/// change. Once this answers, applying the value cannot be refused.
fn validate(state: &MountedUIInstance, binding: UiBindingId, value: &UIBindingValue) -> Result<u32, UiCommandError> {
    let (slot, kind) = slot_of(state, binding)?;
    if value.kind() != Some(kind) {
        return Err(UiCommandError::WrongValueKind);
    }
    if let Some(refusal) = value.unwritable() {
        return Err(refusal);
    }
    for bound in state.bindings_of(slot) {
        writable(state, bound.element, bound.target)?;
        if let CompiledBindingTarget::Property(property) = bound.target {
            state.validate_selection_binding(bound.element, property, value)?;
        }
    }
    Ok(slot)
}

/// Whether `element` still offers `target`, from the same questions the element
/// surface asks before writing the facet itself.
pub fn writable(state: &MountedUIInstance, element: u32, target: CompiledBindingTarget) -> Result<(), UiCommandError> {
    let view = state.view();
    let Some(live) = view.live_node(element) else {
        return Err(UiCommandError::UnknownElement);
    };
    let property = match target {
        CompiledBindingTarget::Property(property) => property,
        CompiledBindingTarget::CustomProperty { declaration } => {
            let offered = live.node().is_element()
                && live
                    .node()
                    .inline_style
                    .get(declaration as usize)
                    .is_some_and(|decl| decl.value.custom_property().is_some());
            return offered.then_some(()).ok_or(UiCommandError::PropertyNotWritable);
        }
    };
    let control = control_kind(view, element);
    let writes_text = match property {
        UiPropertyId::TEXT => true,
        // A text input's value is the text it holds, so a bound value writes
        // the same slot a bound text does.
        UiPropertyId::VALUE => control == Some(ControlKind::TextInput),
        _ => false,
    };
    if writes_text {
        // Replacing text an element does not hold as one writable run would
        // delete what the author wrote.
        return state
            .text_slot_of(element)
            .map(|_| ())
            .ok_or(UiCommandError::TopologyMutation);
    }
    let offered = match property {
        UiPropertyId::TEXT => true,
        UiPropertyId::VALUE => {
            matches!(control, Some(ControlKind::Slider | ControlKind::SplitView))
                || crate::systems::controls::progress::is_progress(view, element)
                || crate::systems::controls::picker::picks_for(view, element)
        }
        UiPropertyId::VALUE_AS_NUMBER => super::value_number::offers_value_as_number(view, element),
        UiPropertyId::CHECKED => control.is_some_and(ControlKind::is_two_state),
        UiPropertyId::READ_ONLY | UiPropertyId::INPUT_MODE => control == Some(ControlKind::TextInput),
        UiPropertyId::EXPANDED => matches!(live.node().tag.as_str(), "details" | "acacia-split-view"),
        UiPropertyId::IMAGE => live.node().tag == "img",
        UiPropertyId::PATH_DATA | UiPropertyId::STROKE_WIDTH => live.node().tag == "path",
        UiPropertyId::VISIBLE | UiPropertyId::ENABLED | UiPropertyId::KEY_CLAIMS | UiPropertyId::CLASS => {
            live.node().is_element()
        }
        UiPropertyId::SELECTED_INDEX | UiPropertyId::SELECTED_KEY | UiPropertyId::SELECTED_KEYS => {
            selection_mode(state, element) == binding_selection_mode(property)
        }
        _ => false,
    };
    offered.then_some(()).ok_or(UiCommandError::PropertyNotWritable)
}

/// How many records the element at `element` may have selected.
fn selection_mode(state: &MountedUIInstance, element: u32) -> UiSelectionMode {
    UiSelectionMode::for_element(
        &state.view().node(element).tag,
        state.value_at(element, SELECTION_MODE_ATTRIBUTE),
        state.value_at(element, "multiple"),
    )
}

/// Invert a Boolean binding value when a negated binding (`!` or inverted attribute) drives its target.
pub(crate) fn invert_boolean(value: &UIBindingValue) -> UIBindingValue {
    match value {
        UIBindingValue::Value(Value::Bool(flag)) => UIBindingValue::boolean(!flag),
        other => other.clone(),
    }
}

/// Drive every element the slot at `slot` binds with `value`, then record it as
/// what the slot holds. Reports whether anything changed.
fn commit(state: &mut MountedUIInstance, slot: u32, value: UIBindingValue) -> bool {
    let previous = state.bindings[slot as usize].take();
    let bound: Vec<(u32, CompiledBindingTarget, bool)> = state
        .bindings_of(slot)
        .map(|binding| (binding.element, binding.target, binding.inverted))
        .collect();
    let inverted_value = invert_boolean(&value);
    let mut changed = false;
    for (element, target, inverted) in bound {
        let driven = if inverted { &inverted_value } else { &value };
        changed |= drive(state, element, target, driven, previous.as_ref());
    }
    // What a slot holds is read back on its own, so a new value is news to a
    // snapshot even when every element it drives already showed it.
    if previous.as_ref() != Some(&value) {
        state.presentation_revision += 1;
    }
    state.bindings[slot as usize] = Some(value);
    changed
}

/// Drive one target on one element, reporting whether it changed.
///
/// `previous` is what the slot last held, which a bound class needs: a class
/// the slot put on the element is the one it takes off again when the slot is
/// written with another name.
pub fn drive(
    state: &mut MountedUIInstance,
    element: u32,
    target: CompiledBindingTarget,
    value: &UIBindingValue,
    previous: Option<&UIBindingValue>,
) -> bool {
    let property = match target {
        CompiledBindingTarget::Property(property) => property,
        CompiledBindingTarget::CustomProperty { declaration } => {
            return match value {
                UIBindingValue::Value(Value::Float(number)) => {
                    state.write_bound_custom_property(element, declaration, *number)
                }
                _ => false,
            };
        }
    };
    match (property, value) {
        (UiPropertyId::KEY_CLAIMS, UIBindingValue::Value(Value::String(keys))) => state
            .live_node_mut(element)
            .is_some_and(|mut live| live.set_value("acacia-key-claims", keys)),
        (UiPropertyId::PATH_DATA, UIBindingValue::Value(Value::String(data))) => state
            .live_node_mut(element)
            .is_some_and(|mut live| live.set_value("d", data)),
        (UiPropertyId::STROKE_WIDTH, UIBindingValue::Value(Value::Float(width))) => {
            let text = width.to_string();
            state
                .live_node_mut(element)
                .is_some_and(|mut live| live.set_value("stroke-width", &text))
        }
        (UiPropertyId::VALUE, UIBindingValue::Value(Value::String(text)))
            if crate::systems::controls::picker::picks_for(state.view(), element) =>
        {
            crate::systems::controls::picker::set_value(state, element, text)
        }
        (UiPropertyId::TEXT | UiPropertyId::VALUE, UIBindingValue::Value(Value::String(text))) => {
            // A field someone is typing into keeps what they typed; the text
            // waits for focus to leave it.
            if let Some(typed) = state.typed_field.as_mut().filter(|typed| typed.control == element) {
                typed.bound = Some(text.clone());
                return false;
            }
            // The element was proved to hold a writable slot, so the write
            // cannot be refused here.
            let changed = state
                .live_node_mut(element)
                .and_then(|mut live| live.write_text(text).ok())
                .unwrap_or(false);
            // What the program writes is the committed value (HTML: setting
            // `value` resets what a later `change` is measured against).
            sync_committed_baseline(state, element);
            changed
        }
        (UiPropertyId::EXPANDED, UIBindingValue::Value(Value::Bool(expanded))) => {
            crate::systems::controls::panels::set_expanded(state, element, *expanded)
        }
        (UiPropertyId::VALUE, UIBindingValue::Value(Value::Float(number))) => {
            let value = number.clamp(f64::from(f32::MIN), f64::from(f32::MAX)) as f32;
            let changed = set_control_value(state, element, value).is_some();
            sync_committed_baseline(state, element);
            changed
        }
        (UiPropertyId::VALUE_AS_NUMBER, UIBindingValue::Value(Value::Float(number))) => {
            super::value_number::set_value_as_number_at(state, element, Some(*number))
        }
        (UiPropertyId::CHECKED, UIBindingValue::Value(Value::Bool(checked))) => set_checked(state, element, *checked),
        (UiPropertyId::VISIBLE, UIBindingValue::Value(Value::Bool(visible))) => state
            .live_node_mut(element)
            .is_some_and(|mut live| live.set_visible(*visible)),
        (UiPropertyId::ENABLED, UIBindingValue::Value(Value::Bool(enabled))) => {
            set_enabled_at(state, element, *enabled)
        }
        (UiPropertyId::READ_ONLY, UIBindingValue::Value(Value::Bool(read_only))) => {
            let text = if *read_only { "true" } else { "false" };
            state
                .live_node_mut(element)
                .is_some_and(|mut live| live.set_value("readonly", text))
        }
        (UiPropertyId::INPUT_MODE, UIBindingValue::Value(Value::String(mode))) => state
            .live_node_mut(element)
            .is_some_and(|mut live| live.set_value("inputmode", mode)),
        (UiPropertyId::SELECTED_INDEX, UIBindingValue::Value(Value::Int(index))) => {
            state.live_node_mut(element).is_some_and(|mut live| {
                live.set_selection(MountedSelection {
                    index: Some(*index),
                    keys: Vec::new(),
                })
            })
        }
        (UiPropertyId::SELECTED_KEY, UIBindingValue::CollectionKey(key)) => {
            state.live_node_mut(element).is_some_and(|mut live| {
                live.set_selection(MountedSelection {
                    index: None,
                    keys: vec![key.clone()],
                })
            })
        }
        (UiPropertyId::SELECTED_KEYS, UIBindingValue::CollectionKeys(keys)) => {
            state.live_node_mut(element).is_some_and(|mut live| {
                live.set_selection(MountedSelection {
                    index: None,
                    keys: keys.clone(),
                })
            })
        }
        (UiPropertyId::IMAGE, UIBindingValue::Value(Value::Asset(asset))) => {
            let text = asset.to_string();
            state
                .live_node_mut(element)
                .is_some_and(|mut live| live.set_value(IMAGE_SOURCE_ATTRIBUTE, &text))
        }
        (UiPropertyId::CLASS, UIBindingValue::Value(Value::String(class_name))) => {
            set_bound_class(state, element, class_name, previous)
        }
        // Every pairing a slot can hold is named above: the value's kind was
        // checked against the slot's, and the slot's kind came from the target.
        _ => false,
    }
}

/// The authored attribute naming what an image element shows.
const IMAGE_SOURCE_ATTRIBUTE: &str = "src";

/// Replace the classes a slot put on an element with the whitespace-separated
/// class names in `class_name`, reporting whether the element's classes
/// changed. An empty value removes every class the slot put on.
fn set_bound_class(
    state: &mut MountedUIInstance,
    element: u32,
    class_name: &str,
    previous: Option<&UIBindingValue>,
) -> bool {
    let Some(mut live) = state.live_node_mut(element) else {
        return false;
    };
    let mut changed = false;
    if let Some(worn) = previous.and_then(UIBindingValue::as_text)
        && worn != class_name
    {
        for token in worn.split_ascii_whitespace() {
            if !class_name.split_ascii_whitespace().any(|next| next == token) {
                changed |= live.write_class(token, false);
            }
        }
    }
    for token in class_name.split_ascii_whitespace() {
        changed |= live.write_class(token, true);
    }
    changed
}
