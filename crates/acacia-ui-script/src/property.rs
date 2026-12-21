//! Serving a control property by its state-property row.
//!
//! Three commands name a control property by identifier: read it, write it,
//! clear it. The state-property registry row says whether the property exists,
//! what may be done with it and which value kinds it takes, so a refusal is
//! read off the row before anything is touched.

use std::ops::Range;

use acacia_ecs::World;
use acacia_ui_api::{
    UIBool, UICollectionKey, UICommandError, UICommandResultValue, UICommandResultValueData, UIElementId,
    UILengthPercentage, UILengthPercentageUnit, UIPropertyAccess, UIPropertyId, UIPropertyValue, UIPropertyValueData,
    UISliceRef, UIStateProperty, UIStringRef, UITextRange,
};
use acacia_value::Value;

use super::{owner, read, write};
use crate::arena::{UIMessageArena, arena_slice, arena_str};
use crate::value::{binding_value, collection_key};
use acacia_ui_mount::CompiledBindingTarget;
use acacia_ui_mount::action_events::UIActionSink;
use acacia_ui_mount::mounted::UIDocumentStore;
use acacia_ui_mount::presentation::binding::{drive, writable};
use acacia_ui_mount::presentation::{
    UIBindingValue, element_of, presentation_checked, presentation_element_rect, presentation_enabled,
    presentation_focus_within, presentation_hidden, presentation_number, presentation_selected_index,
    presentation_selected_key, presentation_selected_keys, presentation_text, presentation_text_selection,
    presentation_value_as_number, set_presentation_checked, set_presentation_enabled, set_presentation_hidden,
    set_presentation_number, set_presentation_selected_index, set_presentation_selected_key,
    set_presentation_selected_keys, set_presentation_text, set_presentation_text_ranges,
    set_presentation_text_selection, set_presentation_value_as_number, try_presentation_set_scroll_offset,
};
use acacia_ui_mount::systems::controls::{ControlKind, control_kind, file, picker};

/// The control-property row `property` names, when it allows `wanted`.
///
/// An identifier that does not name a control property and a control property
/// that does not allow the access are different mistakes, so they are different
/// refusals.
fn row(
    property: UIPropertyId,
    wanted: UIPropertyAccess,
    refused: UICommandError,
) -> Result<&'static UIStateProperty, UICommandError> {
    let row = UIStateProperty::find(property).ok_or(UICommandError::UnknownProperty)?;
    row.access.allows(wanted).then_some(row).ok_or(refused)
}

/// Read one control property of `element`.
///
/// A selection that holds nothing answers no value rather than a refusal.
pub(super) fn get(
    world: &World,
    store: &UIDocumentStore,
    element: UIElementId,
    property: UIPropertyId,
    out: &mut UIMessageArena,
) -> Result<UICommandResultValue, UICommandError> {
    let _ = row(property, UIPropertyAccess::READ, UICommandError::PropertyNotReadable)?;
    let value = state_value(world, store, element, property, out)?.map(UIPropertyValue::new);
    Ok(value.map_or_else(UICommandResultValue::none, |value| {
        UICommandResultValue::new(UICommandResultValueData::Property(value))
    }))
}

/// What one piece of element state holds, or `None` for an empty selection.
fn state_value(
    world: &World,
    store: &UIDocumentStore,
    element: UIElementId,
    property: UIPropertyId,
    out: &mut UIMessageArena,
) -> Result<Option<UIPropertyValueData>, UICommandError> {
    use UIPropertyValueData as Data;
    // Focus is held by a window rather than by one mounted instance, so it is
    // the one piece of state answered from the store as a whole.
    if property == UIPropertyId::FOCUS_WITHIN {
        let within = presentation_focus_within(world, store, element)?;
        return Ok(Some(Data::Boolean(UIBool::new(within))));
    }
    read(world, store, element, |world, state| {
        let views = acacia_ui_mount::ecs_dom::UIWorldViews::new(world);
        let view = views.tree(state);
        Ok(Some(match property {
            UIPropertyId::TEXT => Data::String(out.push_str(&presentation_text(world, state, element)?)),
            // A text field's value is the text it holds; every other control
            // that has a value holds a number.
            UIPropertyId::VALUE if is_text_input(view, element_of(world, state, element)?) => {
                Data::String(out.push_str(&presentation_text(world, state, element)?))
            }
            // An input that picks its value holds it as the string it picked.
            UIPropertyId::VALUE if picker::picks_for(view, element_of(world, state, element)?) => {
                Data::String(out.push_str(picker::value(view, element_of(world, state, element)?)))
            }
            // A file input's value is the name of its first file.
            UIPropertyId::VALUE if file::is_file(view, element_of(world, state, element)?) => {
                Data::String(out.push_str(file::value(view, element_of(world, state, element)?)))
            }
            UIPropertyId::VALUE => Data::Number(presentation_number(world, state, element)?),
            UIPropertyId::VALUE_AS_NUMBER => match presentation_value_as_number(world, state, element)? {
                Some(number) => Data::Number(number),
                None => return Ok(None),
            },
            UIPropertyId::CHECKED => Data::Boolean(UIBool::new(presentation_checked(world, state, element)?)),
            UIPropertyId::ENABLED => Data::Boolean(UIBool::new(presentation_enabled(world, state, element)?)),
            UIPropertyId::HIDDEN => Data::Boolean(UIBool::new(presentation_hidden(world, state, element)?)),
            UIPropertyId::SELECTED_INDEX => match presentation_selected_index(world, state, element)? {
                Some(index) => Data::Integer(index),
                None => return Ok(None),
            },
            UIPropertyId::SELECTED_KEY => match presentation_selected_key(world, state, element)? {
                Some(key) => Data::CollectionKey(collection_key(&key, out)),
                None => return Ok(None),
            },
            UIPropertyId::SELECTED_KEYS => {
                let keys: Vec<UICollectionKey> = presentation_selected_keys(world, state, element)?
                    .iter()
                    .map(|key| collection_key(key, out))
                    .collect();
                Data::CollectionKeyList(out.push_slice(&keys))
            }
            UIPropertyId::FILES => {
                let node = element_of(world, state, element)?;
                if !file::is_file(view, node) {
                    return Err(UICommandError::WrongValueKind);
                }
                let keys: Vec<UICollectionKey> = file::files(view, node)
                    .iter()
                    .map(|path| UICollectionKey::text(out.push_str(&path.to_string_lossy())))
                    .collect();
                Data::CollectionKeyList(out.push_slice(&keys))
            }
            UIPropertyId::RECT => Data::Rect(presentation_element_rect(world, state, element)?),
            UIPropertyId::TEXT_SELECTION => {
                let (anchor, focus) = presentation_text_selection(world, state, element)?;
                let offset = |at: usize| u32::try_from(at).map_err(|_| UICommandError::PropertyNotReadable);
                Data::Range(UITextRange {
                    start: offset(anchor)?,
                    end: offset(focus)?,
                    class: UIStringRef::EMPTY,
                })
            }
            // A row that allows reading and is not named above was added to
            // the registry without a reader.
            _ => return Err(UICommandError::PropertyNotReadable),
        }))
    })
}

/// Write one control property of `element`, reporting whether anything changed.
pub(super) fn set(
    world: &mut World,
    store: &mut UIDocumentStore,
    stream: Option<&mut UIActionSink<'_>>,
    element: UIElementId,
    property: UIPropertyId,
    value: &UIPropertyValue,
    arena: &[u8],
) -> Result<bool, UICommandError> {
    let state_row = row(property, UIPropertyAccess::WRITE, UICommandError::PropertyNotWritable)?;
    set_state(world, store, stream, element, state_row, value, arena)
}

/// Write one piece of element state.
fn set_state(
    world: &mut World,
    store: &mut UIDocumentStore,
    stream: Option<&mut UIActionSink<'_>>,
    element: UIElementId,
    row: &UIStateProperty,
    value: &UIPropertyValue,
    arena: &[u8],
) -> Result<bool, UICommandError> {
    if !row.kinds.contains(&value.kind()) {
        return Err(UICommandError::WrongValueKind);
    }
    let property = row.id;
    if property == UIPropertyId::SCROLL_OFFSET {
        let Ok(UIPropertyValueData::Position2(offset)) = value.data() else {
            return Err(UICommandError::WrongValueKind);
        };
        let offset = [local_pixels(offset.x)?, local_pixels(offset.y)?];
        let canvas = owner(world, store, element)?;
        let state = store.get_mut(canvas).ok_or(UICommandError::UnknownElement)?;
        return try_presentation_set_scroll_offset(world, state, stream, canvas, element, offset);
    }
    if property == UIPropertyId::TEXT_RANGES {
        let Ok(UIPropertyValueData::RangeList(list)) = value.data() else {
            return Err(UICommandError::WrongValueKind);
        };
        let ranges = text_ranges(arena, list).ok_or(UICommandError::WrongValueKind)?;
        return write(world, store, element, |world, state| {
            set_presentation_text_ranges(world, state, element, &ranges)
        });
    }
    if property == UIPropertyId::TEXT_SELECTION {
        // A selection is two ends and nothing drawn in a class of its own.
        let Ok(UIPropertyValueData::Range(range)) = value.data() else {
            return Err(UICommandError::WrongValueKind);
        };
        if range.class.byte_len != 0 {
            return Err(UICommandError::WrongValueKind);
        }
        return write(world, store, element, |world, state| {
            set_presentation_text_selection(world, state, element, range.start as usize, range.end as usize)
        });
    }
    // Every other piece of state holds what a binding slot can hold, so the
    // value is read once into that shape and refused by the same limits.
    let value = binding_value(value.to_value().ok_or(UICommandError::WrongValueKind)?, arena)?;
    if let Some(refused) = value.unwritable() {
        return Err(refused);
    }
    write(world, store, element, |world, state| match (property, &value) {
        (UIPropertyId::TEXT, UIBindingValue::Value(Value::String(text))) => {
            set_presentation_text(world, state, element, text)
        }
        (UIPropertyId::VALUE, UIBindingValue::Value(Value::String(text))) => {
            let node = element_of(world, state, element)?;
            let (picks, is_file_el, is_text_el) = {
                let views = acacia_ui_mount::ecs_dom::UIWorldViews::new(world);
                let view = views.tree(state);
                (
                    picker::picks_for(view, node),
                    file::is_file(view, node),
                    is_text_input(view, node),
                )
            };
            if picks {
                return Ok(picker::set_value(world, state, node, text));
            }
            if is_file_el {
                return file::set_value(world, state, node, text);
            }
            if !is_text_el {
                return Err(UICommandError::WrongValueKind);
            }
            set_presentation_text(world, state, element, text)
        }
        (UIPropertyId::VALUE, UIBindingValue::Value(Value::Float(number))) => {
            set_presentation_number(world, state, element, *number)
        }
        (UIPropertyId::VALUE_AS_NUMBER, UIBindingValue::Value(Value::Float(number))) => {
            set_presentation_value_as_number(world, state, element, Some(*number))
        }
        (UIPropertyId::CHECKED, UIBindingValue::Value(Value::Bool(checked))) => {
            set_presentation_checked(world, state, element, *checked)
        }
        (UIPropertyId::ENABLED, UIBindingValue::Value(Value::Bool(enabled))) => {
            set_presentation_enabled(world, state, element, *enabled)
        }
        (UIPropertyId::HIDDEN, UIBindingValue::Value(Value::Bool(hidden))) => {
            set_presentation_hidden(world, state, element, *hidden)
        }
        (UIPropertyId::SELECTED_INDEX, UIBindingValue::Value(Value::Int(index))) => {
            set_presentation_selected_index(world, state, element, Some(*index))
        }
        (UIPropertyId::SELECTED_KEY, UIBindingValue::CollectionKey(key)) => {
            set_presentation_selected_key(world, state, element, Some(key.clone()))
        }
        (UIPropertyId::SELECTED_KEYS, UIBindingValue::CollectionKeys(keys)) => {
            set_presentation_selected_keys(world, state, element, keys)
        }
        // What is left has no facet command of its own: it is state only a
        // binding drove until now, so it is written the way a binding writes
        // it, after the same question about whether the element offers it.
        _ => {
            let node = element_of(world, state, element)?;
            let target = CompiledBindingTarget::Property(property);
            writable(world, state, node, target)?;
            Ok(drive(world, state, node, target, &value, None))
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
    world: &mut World,
    store: &mut UIDocumentStore,
    element: UIElementId,
    property: UIPropertyId,
) -> Result<bool, UICommandError> {
    let _ = row(property, UIPropertyAccess::CLEAR, UICommandError::PropertyNotWritable)?;
    write(world, store, element, |world, state| match property {
        UIPropertyId::SELECTED_INDEX => set_presentation_selected_index(world, state, element, None),
        UIPropertyId::SELECTED_KEY => set_presentation_selected_key(world, state, element, None),
        UIPropertyId::SELECTED_KEYS => set_presentation_selected_keys(world, state, element, &[]),
        UIPropertyId::VALUE_AS_NUMBER => set_presentation_value_as_number(world, state, element, None),
        // A row that allows clearing and is not named above was added to
        // the registry without a way to empty it.
        _ => Err(UICommandError::PropertyNotWritable),
    })
}

/// The runs a range list names in `arena`, as byte bounds and class names, or
/// `None` when the arena does not hold them.
fn text_ranges(arena: &[u8], list: UISliceRef<UITextRange>) -> Option<Vec<(Range<usize>, &str)>> {
    arena_slice(arena, list)?
        .into_iter()
        .map(|range| {
            let class = arena_str(arena, range.class)?;
            Some((range.start as usize..range.end as usize, class))
        })
        .collect()
}

/// Whether `node` is a field that holds text.
fn is_text_input(view: acacia_ui_mount::ecs_dom::UITreeView<'_, '_>, node: acacia_core::Entity) -> bool {
    control_kind(view, node) == Some(ControlKind::TextInput)
}

/// A scroll distance in local pixels.
///
/// Scrolling is measured in the pixels the content is laid out in; a
/// percentage or a font-relative length would need a reference this command
/// does not carry.
fn local_pixels(length: UILengthPercentage) -> Result<f32, UICommandError> {
    match length.unit {
        UILengthPercentageUnit::Px => Ok(length.value),
        _ => Err(UICommandError::WrongValueKind),
    }
}
