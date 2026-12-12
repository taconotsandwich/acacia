//! Serving a control property by its state-property row.
//!
//! Three commands name a control property by identifier: read it, write it,
//! clear it. The state-property registry row says whether the property exists,
//! what may be done with it and which value kinds it takes, so a refusal is
//! read off the row before anything is touched.

use std::ops::Range;

use acacia_ecs::World;
use acacia_ui_api::{
    UiBool, UiCollectionKey, UiCommandError, UiCommandResultValue, UiCommandResultValueData, UiElementId,
    UiLengthPercentage, UiLengthPercentageUnit, UiPropertyAccess, UiPropertyId, UiPropertyValue, UiPropertyValueData,
    UiRange, UiSliceRef, UiStateProperty, UiStringRef,
};
use acacia_value::Value;

use super::{owner, read, write};
use crate::arena::{UiMessageArena, arena_slice, arena_str};
use crate::value::{binding_value, collection_key};
use acacia_ui_mount::CompiledBindingTarget;
use acacia_ui_mount::action_events::UiActionSink;
use acacia_ui_mount::mounted::UiDocumentStore;
use acacia_ui_mount::presentation::binding::{drive, writable};
use acacia_ui_mount::presentation::{
    UiBindingValue, element_of, presentation_checked, presentation_element_rect, presentation_enabled,
    presentation_focus_within, presentation_number, presentation_selected_index, presentation_selected_key,
    presentation_selected_keys, presentation_text, presentation_text_selection, presentation_value_as_number,
    presentation_visible, set_presentation_checked, set_presentation_enabled, set_presentation_number,
    set_presentation_selected_index, set_presentation_selected_key, set_presentation_selected_keys,
    set_presentation_text, set_presentation_text_ranges, set_presentation_text_selection,
    set_presentation_value_as_number, set_presentation_visible, try_presentation_set_scroll_offset,
};
use acacia_ui_mount::systems::controls::{ControlKind, control_kind, file, picker};

/// The control-property row `property` names, when it allows `wanted`.
///
/// An identifier that does not name a control property and a control property
/// that does not allow the access are different mistakes, so they are different
/// refusals.
fn row(
    property: UiPropertyId,
    wanted: UiPropertyAccess,
    refused: UiCommandError,
) -> Result<&'static UiStateProperty, UiCommandError> {
    let row = UiStateProperty::find(property).ok_or(UiCommandError::UnknownProperty)?;
    row.access.allows(wanted).then_some(row).ok_or(refused)
}

/// Read one control property of `element`.
///
/// A selection that holds nothing answers no value rather than a refusal.
pub(super) fn get(
    world: &World,
    store: &UiDocumentStore,
    element: UiElementId,
    property: UiPropertyId,
    out: &mut UiMessageArena,
) -> Result<UiCommandResultValue, UiCommandError> {
    let _ = row(property, UiPropertyAccess::READ, UiCommandError::PropertyNotReadable)?;
    let value = state_value(world, store, element, property, out)?.map(UiPropertyValue::new);
    Ok(value.map_or_else(UiCommandResultValue::none, |value| {
        UiCommandResultValue::new(UiCommandResultValueData::Property(value))
    }))
}

/// What one piece of element state holds, or `None` for an empty selection.
fn state_value(
    world: &World,
    store: &UiDocumentStore,
    element: UiElementId,
    property: UiPropertyId,
    out: &mut UiMessageArena,
) -> Result<Option<UiPropertyValueData>, UiCommandError> {
    use UiPropertyValueData as Data;
    // Focus is held by a window rather than by one mounted instance, so it is
    // the one piece of state answered from the store as a whole.
    if property == UiPropertyId::FOCUS_WITHIN {
        let within = presentation_focus_within(store, element)?;
        return Ok(Some(Data::Boolean(UiBool::new(within))));
    }
    read(store, element, |state| {
        Ok(Some(match property {
            UiPropertyId::TEXT => Data::String(out.push_str(&presentation_text(state, element)?)),
            // A text field's value is the text it holds; every other control
            // that has a value holds a number.
            UiPropertyId::VALUE if is_text_input(state, element_of(state, element)?) => {
                Data::String(out.push_str(&presentation_text(state, element)?))
            }
            // An input that picks its value holds it as the string it picked.
            UiPropertyId::VALUE if picker::picks_for(state.view(), element_of(state, element)?) => {
                Data::String(out.push_str(picker::value(state.view(), element_of(state, element)?)))
            }
            // A file input's value is the name of its first file.
            UiPropertyId::VALUE if file::is_file(state.view(), element_of(state, element)?) => {
                Data::String(out.push_str(file::value(state.view(), element_of(state, element)?)))
            }
            UiPropertyId::VALUE => Data::Number(presentation_number(state, element)?),
            UiPropertyId::VALUE_AS_NUMBER => match presentation_value_as_number(state, element)? {
                Some(number) => Data::Number(number),
                None => return Ok(None),
            },
            UiPropertyId::CHECKED => Data::Boolean(UiBool::new(presentation_checked(state, element)?)),
            UiPropertyId::ENABLED => Data::Boolean(UiBool::new(presentation_enabled(state, element)?)),
            UiPropertyId::VISIBLE => Data::Boolean(UiBool::new(presentation_visible(state, element)?)),
            UiPropertyId::SELECTED_INDEX => match presentation_selected_index(state, element)? {
                Some(index) => Data::Integer(index),
                None => return Ok(None),
            },
            UiPropertyId::SELECTED_KEY => match presentation_selected_key(state, element)? {
                Some(key) => Data::CollectionKey(collection_key(&key, out)),
                None => return Ok(None),
            },
            UiPropertyId::SELECTED_KEYS => {
                let keys: Vec<UiCollectionKey> = presentation_selected_keys(state, element)?
                    .iter()
                    .map(|key| collection_key(key, out))
                    .collect();
                Data::CollectionKeyList(out.push_slice(&keys))
            }
            UiPropertyId::FILES => {
                let node = element_of(state, element)?;
                if !file::is_file(state.view(), node) {
                    return Err(UiCommandError::WrongValueKind);
                }
                let keys: Vec<UiCollectionKey> = file::files(state.view(), node)
                    .iter()
                    .map(|path| UiCollectionKey::text(out.push_str(&path.to_string_lossy())))
                    .collect();
                Data::CollectionKeyList(out.push_slice(&keys))
            }
            UiPropertyId::RECT => Data::Rect(presentation_element_rect(world, state, element)?),
            UiPropertyId::TEXT_SELECTION => {
                let (anchor, focus) = presentation_text_selection(state, element)?;
                let offset = |at: usize| u32::try_from(at).map_err(|_| UiCommandError::PropertyNotReadable);
                Data::Range(UiRange {
                    start: offset(anchor)?,
                    end: offset(focus)?,
                    class: UiStringRef::EMPTY,
                })
            }
            // A row that allows reading and is not named above was added to
            // the registry without a reader.
            _ => return Err(UiCommandError::PropertyNotReadable),
        }))
    })
}

/// Write one control property of `element`, reporting whether anything changed.
pub(super) fn set(
    store: &mut UiDocumentStore,
    stream: Option<&mut UiActionSink<'_>>,
    element: UiElementId,
    property: UiPropertyId,
    value: &UiPropertyValue,
    arena: &[u8],
) -> Result<bool, UiCommandError> {
    let state_row = row(property, UiPropertyAccess::WRITE, UiCommandError::PropertyNotWritable)?;
    set_state(store, stream, element, state_row, value, arena)
}

/// Write one piece of element state.
fn set_state(
    store: &mut UiDocumentStore,
    stream: Option<&mut UiActionSink<'_>>,
    element: UiElementId,
    row: &UiStateProperty,
    value: &UiPropertyValue,
    arena: &[u8],
) -> Result<bool, UiCommandError> {
    if !row.kinds.contains(&value.kind()) {
        return Err(UiCommandError::WrongValueKind);
    }
    let property = row.id;
    if property == UiPropertyId::SCROLL_OFFSET {
        let Ok(UiPropertyValueData::Position2(offset)) = value.data() else {
            return Err(UiCommandError::WrongValueKind);
        };
        let offset = [local_pixels(offset.x)?, local_pixels(offset.y)?];
        let canvas = owner(store, element)?;
        let state = store.get_mut(canvas).ok_or(UiCommandError::UnknownElement)?;
        return try_presentation_set_scroll_offset(state, stream, canvas, element, offset);
    }
    if property == UiPropertyId::TEXT_RANGES {
        let Ok(UiPropertyValueData::RangeList(list)) = value.data() else {
            return Err(UiCommandError::WrongValueKind);
        };
        let ranges = text_ranges(arena, list).ok_or(UiCommandError::WrongValueKind)?;
        return write(store, element, |state| {
            set_presentation_text_ranges(state, element, &ranges)
        });
    }
    if property == UiPropertyId::TEXT_SELECTION {
        // A selection is two ends and nothing drawn in a class of its own.
        let Ok(UiPropertyValueData::Range(range)) = value.data() else {
            return Err(UiCommandError::WrongValueKind);
        };
        if range.class.byte_len != 0 {
            return Err(UiCommandError::WrongValueKind);
        }
        return write(store, element, |state| {
            set_presentation_text_selection(state, element, range.start as usize, range.end as usize)
        });
    }
    // Every other piece of state holds what a binding slot can hold, so the
    // value is read once into that shape and refused by the same limits.
    let value = binding_value(value.to_value().ok_or(UiCommandError::WrongValueKind)?, arena)?;
    if let Some(refused) = value.unwritable() {
        return Err(refused);
    }
    write(store, element, |state| match (property, &value) {
        (UiPropertyId::TEXT, UiBindingValue::Value(Value::String(text))) => set_presentation_text(state, element, text),
        (UiPropertyId::VALUE, UiBindingValue::Value(Value::String(text))) => {
            let node = element_of(state, element)?;
            if picker::picks_for(state.view(), node) {
                return Ok(picker::set_value(state, node, text));
            }
            if file::is_file(state.view(), node) {
                return file::set_value(state, node, text);
            }
            if !is_text_input(state, node) {
                return Err(UiCommandError::WrongValueKind);
            }
            set_presentation_text(state, element, text)
        }
        (UiPropertyId::VALUE, UiBindingValue::Value(Value::Float(number))) => {
            set_presentation_number(state, element, *number)
        }
        (UiPropertyId::VALUE_AS_NUMBER, UiBindingValue::Value(Value::Float(number))) => {
            set_presentation_value_as_number(state, element, Some(*number))
        }
        (UiPropertyId::CHECKED, UiBindingValue::Value(Value::Bool(checked))) => {
            set_presentation_checked(state, element, *checked)
        }
        (UiPropertyId::ENABLED, UiBindingValue::Value(Value::Bool(enabled))) => {
            set_presentation_enabled(state, element, *enabled)
        }
        (UiPropertyId::VISIBLE, UiBindingValue::Value(Value::Bool(visible))) => {
            set_presentation_visible(state, element, *visible)
        }
        (UiPropertyId::SELECTED_INDEX, UiBindingValue::Value(Value::Int(index))) => {
            set_presentation_selected_index(state, element, Some(*index))
        }
        (UiPropertyId::SELECTED_KEY, UiBindingValue::CollectionKey(key)) => {
            set_presentation_selected_key(state, element, Some(key.clone()))
        }
        (UiPropertyId::SELECTED_KEYS, UiBindingValue::CollectionKeys(keys)) => {
            set_presentation_selected_keys(state, element, keys)
        }
        // What is left has no facet command of its own: it is state only a
        // binding drove until now, so it is written the way a binding writes
        // it, after the same question about whether the element offers it.
        _ => {
            let node = element_of(state, element)?;
            let target = CompiledBindingTarget::Property(property);
            writable(state, node, target)?;
            Ok(drive(state, node, target, &value, None))
        }
    })
}

/// Hand one control property of `element` back to what it would be unwritten.
///
/// A selection goes back to holding nothing. Other element state has no
/// unwritten value to go back to -- an element is checked or it is not -- so
/// its row does not allow clearing and the request is refused before the
/// element is looked at.
pub(super) fn clear(
    store: &mut UiDocumentStore,
    element: UiElementId,
    property: UiPropertyId,
) -> Result<bool, UiCommandError> {
    let _ = row(property, UiPropertyAccess::CLEAR, UiCommandError::PropertyNotWritable)?;
    write(store, element, |state| match property {
        UiPropertyId::SELECTED_INDEX => set_presentation_selected_index(state, element, None),
        UiPropertyId::SELECTED_KEY => set_presentation_selected_key(state, element, None),
        UiPropertyId::SELECTED_KEYS => set_presentation_selected_keys(state, element, &[]),
        UiPropertyId::VALUE_AS_NUMBER => set_presentation_value_as_number(state, element, None),
        // A row that allows clearing and is not named above was added to
        // the registry without a way to empty it.
        _ => Err(UiCommandError::PropertyNotWritable),
    })
}

/// The runs a range list names in `arena`, as byte bounds and class names, or
/// `None` when the arena does not hold them.
fn text_ranges(arena: &[u8], list: UiSliceRef<UiRange>) -> Option<Vec<(Range<usize>, &str)>> {
    arena_slice(arena, list)?
        .into_iter()
        .map(|range| {
            let class = arena_str(arena, range.class)?;
            Some((range.start as usize..range.end as usize, class))
        })
        .collect()
}

/// Whether `node` is a field that holds text.
fn is_text_input(state: &acacia_ui_mount::MountedUiInstance, node: u32) -> bool {
    control_kind(state.view(), node) == Some(ControlKind::TextInput)
}

/// A scroll distance in local pixels.
///
/// Scrolling is measured in the pixels the content is laid out in; a
/// percentage or a font-relative length would need a reference this command
/// does not carry.
fn local_pixels(length: UiLengthPercentage) -> Result<f32, UiCommandError> {
    match length.unit {
        UiLengthPercentageUnit::Px => Ok(length.value),
        _ => Err(UiCommandError::WrongValueKind),
    }
}
