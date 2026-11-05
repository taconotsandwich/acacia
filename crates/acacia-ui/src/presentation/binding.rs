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
use acacia_ui_api::{SELECTION_MODE_ATTRIBUTE, UiBindingId, UiCommandError, UiSelectionMode};
use acacia_ui_core::{CompiledBindingKind, CompiledBindingTarget};

use super::value::set_enabled_at;
use crate::MountedUiInstance;
use crate::mounted::{MountedSelection, UiSelectionKey};
use crate::systems::controls::{ControlKind, control_kind, set_checked, set_control_value};

/// One value a binding slot carries.
///
/// Each spelling is a distinct kind: nothing converts between them, so a value
/// that does not carry what the slot was compiled to carry is refused rather
/// than coerced into something the author did not write.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum UiBindingValue {
    /// A true or false state.
    Boolean(bool),
    /// A whole number, such as a selected position.
    Integer(i64),
    /// A finite real number, such as a slider's value.
    Number(f64),
    /// Text.
    Text(String),
    /// An asset, such as an image source.
    Asset(AssetId),
    /// One key into a collection.
    CollectionKey(UiSelectionKey),
    /// Several keys into a collection, in the order they were written.
    CollectionKeys(Vec<UiSelectionKey>),
}

impl UiBindingValue {
    /// The kind of slot this value may be written into.
    pub fn kind(&self) -> CompiledBindingKind {
        match self {
            Self::Boolean(_) => CompiledBindingKind::Boolean,
            Self::Integer(_) => CompiledBindingKind::Integer,
            Self::Number(_) => CompiledBindingKind::Number,
            Self::Text(_) => CompiledBindingKind::Text,
            Self::Asset(_) => CompiledBindingKind::Asset,
            Self::CollectionKey(_) => CompiledBindingKind::CollectionKey,
            Self::CollectionKeys(_) => CompiledBindingKind::CollectionKeys,
        }
    }

    /// Why this value cannot be written at all, whatever slot it names.
    ///
    /// These are the same limits the element surface applies to the facets a
    /// binding drives, stated once so a batch is refused before it starts
    /// rather than in the middle.
    pub(crate) fn unwritable(&self) -> Option<UiCommandError> {
        let refused = match self {
            // A value that is not a number says nothing a slider can hold.
            Self::Number(value) => !value.is_finite(),
            // A position before the first record is no position at all.
            Self::Integer(value) => *value < 0,
            // The same key twice says one record is selected twice, which is
            // not a selection anything can hold.
            Self::CollectionKeys(keys) => keys
                .iter()
                .enumerate()
                .any(|(position, key)| keys[position + 1..].contains(key)),
            _ => false,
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
    pub value: UiBindingValue,
}

/// What one binding slot currently holds, or `None` when nothing has been
/// committed into it.
pub fn presentation_binding(
    state: &MountedUiInstance,
    binding: UiBindingId,
) -> Result<Option<UiBindingValue>, UiCommandError> {
    let (slot, _) = slot_of(state, binding)?;
    Ok(state.bindings[slot as usize].clone())
}

/// Write one value into one binding slot, reporting whether anything changed.
///
/// One update is one transaction: it is checked the same way a batch is and
/// answers the reason it was refused, which a batch cannot do because a batch
/// is refused as a whole.
pub fn set_presentation_binding(
    state: &mut MountedUiInstance,
    binding: UiBindingId,
    value: UiBindingValue,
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
    state: &mut MountedUiInstance,
    updates: &[UiBindingWrite],
) -> Result<bool, UiCommandError> {
    let mut staged: Vec<(u32, UiBindingValue)> = Vec::with_capacity(updates.len());
    for update in updates {
        let slot = validate(state, update.binding, &update.value)
            .map_err(|_| UiCommandError::TransactionRejected)?;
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
fn slot_of(
    state: &MountedUiInstance,
    binding: UiBindingId,
) -> Result<(u32, CompiledBindingKind), UiCommandError> {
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
fn validate(
    state: &MountedUiInstance,
    binding: UiBindingId,
    value: &UiBindingValue,
) -> Result<u32, UiCommandError> {
    let (slot, kind) = slot_of(state, binding)?;
    if value.kind() != kind {
        return Err(UiCommandError::WrongValueKind);
    }
    if let Some(refusal) = value.unwritable() {
        return Err(refusal);
    }
    for bound in state.bindings_of(slot) {
        writable(state, bound.element, bound.target)?;
        state.validate_selection_binding(bound.element, bound.target, value)?;
    }
    Ok(slot)
}

/// Whether `element` still offers `target`, from the same questions the element
/// surface asks before writing the facet itself.
pub(crate) fn writable(
    state: &MountedUiInstance,
    element: u32,
    target: CompiledBindingTarget,
) -> Result<(), UiCommandError> {
    if element as usize >= state.nodes.len() {
        return Err(UiCommandError::UnknownElement);
    }
    let control = control_kind(state.view(), element);
    let writes_text = match target {
        CompiledBindingTarget::Text => true,
        // A text input's value is the text it holds, so a bound value writes
        // the same slot a bound text does.
        CompiledBindingTarget::Value => control == Some(ControlKind::TextInput),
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
    let offered = match target {
        CompiledBindingTarget::Text => true,
        CompiledBindingTarget::Value => {
            matches!(control, Some(ControlKind::Slider | ControlKind::SplitView))
                || crate::systems::controls::progress::is_progress(state.view(), element)
        }
        CompiledBindingTarget::Checked => control.is_some_and(ControlKind::is_two_state),
        CompiledBindingTarget::ReadOnly | CompiledBindingTarget::DigitsOnly => {
            control == Some(ControlKind::TextInput)
        }
        CompiledBindingTarget::Expanded => matches!(
            state.view().node(element).tag.as_str(),
            "foldout" | "split-view"
        ),
        CompiledBindingTarget::Image => state.view().node(element).tag == "img",
        CompiledBindingTarget::PathData | CompiledBindingTarget::StrokeWidth => {
            state.view().node(element).tag == "vector-path"
        }
        CompiledBindingTarget::Visible
        | CompiledBindingTarget::Enabled
        | CompiledBindingTarget::KeyClaims
        | CompiledBindingTarget::Class => state.dom().nodes[element as usize].is_element(),
        CompiledBindingTarget::SelectedIndex
        | CompiledBindingTarget::SelectedKey
        | CompiledBindingTarget::SelectedKeys => {
            selection_mode(state, element) == target.selection_mode()
        }
    };
    offered
        .then_some(())
        .ok_or(UiCommandError::PropertyNotWritable)
}

/// How many records the element at `element` may have selected.
fn selection_mode(state: &MountedUiInstance, element: u32) -> UiSelectionMode {
    UiSelectionMode::for_element(
        &state.view().node(element).tag,
        state.value_at(element, SELECTION_MODE_ATTRIBUTE),
        state.value_at(element, "multiple"),
    )
}

/// Drive every element the slot at `slot` binds with `value`, then record it as
/// what the slot holds. Reports whether anything changed.
fn commit(state: &mut MountedUiInstance, slot: u32, value: UiBindingValue) -> bool {
    let previous = state.bindings[slot as usize].take();
    let bound: Vec<(u32, CompiledBindingTarget)> = state
        .bindings_of(slot)
        .map(|binding| (binding.element, binding.target))
        .collect();
    let mut changed = false;
    for (element, target) in bound {
        changed |= drive(state, element, target, &value, previous.as_ref());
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
pub(crate) fn drive(
    state: &mut MountedUiInstance,
    element: u32,
    target: CompiledBindingTarget,
    value: &UiBindingValue,
    previous: Option<&UiBindingValue>,
) -> bool {
    match (target, value) {
        (CompiledBindingTarget::KeyClaims, UiBindingValue::Text(keys)) => {
            state.set_value_at(element, "key-claims", keys)
        }
        (CompiledBindingTarget::PathData, UiBindingValue::Text(data)) => {
            state.set_value_at(element, "d", data)
        }
        (CompiledBindingTarget::StrokeWidth, UiBindingValue::Number(width)) => {
            state.set_value_at(element, "stroke-width", &width.to_string())
        }
        (
            CompiledBindingTarget::Text | CompiledBindingTarget::Value,
            UiBindingValue::Text(text),
        ) => {
            // A field someone is typing into keeps what they typed; the text
            // waits for focus to leave it.
            if let Some(typed) = state
                .typed_field
                .as_mut()
                .filter(|typed| typed.control == element)
            {
                typed.bound = Some(text.clone());
                return false;
            }
            // The element was proved to hold a writable slot, so the write
            // cannot be refused here.
            state.write_text_at(element, text).unwrap_or(false)
        }
        (CompiledBindingTarget::Expanded, UiBindingValue::Boolean(expanded)) => {
            crate::systems::controls::panels::set_expanded(state, element, *expanded)
        }
        (CompiledBindingTarget::Value, UiBindingValue::Number(number)) => {
            let value = number.clamp(f64::from(f32::MIN), f64::from(f32::MAX)) as f32;
            set_control_value(state, element, value).is_some()
        }
        (CompiledBindingTarget::Checked, UiBindingValue::Boolean(checked)) => {
            set_checked(state, element, *checked)
        }
        (CompiledBindingTarget::Visible, UiBindingValue::Boolean(visible)) => {
            state.set_visible_at(element, *visible)
        }
        (CompiledBindingTarget::Enabled, UiBindingValue::Boolean(enabled)) => {
            set_enabled_at(state, element, *enabled)
        }
        (CompiledBindingTarget::ReadOnly, UiBindingValue::Boolean(read_only)) => state
            .set_value_at(
                element,
                "readonly",
                if *read_only { "true" } else { "false" },
            ),
        (CompiledBindingTarget::DigitsOnly, UiBindingValue::Boolean(digits_only)) => state
            .set_value_at(
                element,
                "digits-only",
                if *digits_only { "true" } else { "false" },
            ),
        (CompiledBindingTarget::SelectedIndex, UiBindingValue::Integer(index)) => state
            .set_selection_at(
                element,
                MountedSelection {
                    index: Some(*index),
                    keys: Vec::new(),
                },
            ),
        (CompiledBindingTarget::SelectedKey, UiBindingValue::CollectionKey(key)) => state
            .set_selection_at(
                element,
                MountedSelection {
                    index: None,
                    keys: vec![key.clone()],
                },
            ),
        (CompiledBindingTarget::SelectedKeys, UiBindingValue::CollectionKeys(keys)) => state
            .set_selection_at(
                element,
                MountedSelection {
                    index: None,
                    keys: keys.clone(),
                },
            ),
        (CompiledBindingTarget::Image, UiBindingValue::Asset(asset)) => {
            state.set_value_at(element, IMAGE_SOURCE_ATTRIBUTE, &asset.to_string())
        }
        (CompiledBindingTarget::Class, UiBindingValue::Text(class_name)) => {
            set_bound_class(state, element, class_name, previous)
        }
        // Every pairing a slot can hold is named above: the value's kind was
        // checked against the slot's, and the slot's kind came from the target.
        _ => false,
    }
}

/// The authored attribute naming what an image element shows.
const IMAGE_SOURCE_ATTRIBUTE: &str = "src";

/// Replace the class a slot put on an element with `class_name`, reporting
/// whether the element's classes changed. An empty name puts none on.
fn set_bound_class(
    state: &mut MountedUiInstance,
    element: u32,
    class_name: &str,
    previous: Option<&UiBindingValue>,
) -> bool {
    let mut changed = false;
    if let Some(UiBindingValue::Text(worn)) = previous {
        if worn != class_name && !worn.is_empty() {
            changed |= state.write_class_at(element, worn, false);
        }
    }
    if !class_name.is_empty() {
        changed |= state.write_class_at(element, class_name, true);
    }
    changed
}
