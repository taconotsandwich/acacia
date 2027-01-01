//! Text positions of a field counted in UTF-16 code units, the units of a C#
//! string, turned into the UTF-8 byte offsets the field keeps.

use std::ops::Range;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::UICommandError;

use super::text_ranges::set_presentation_text_ranges;
use super::text_selection::{presentation_text_selection, set_presentation_text_selection};
use super::{check, writable_text_field};
use crate::MountedUIInstance;

/// Turns UTF-16 offsets into `text` into byte offsets, walking the text once
/// while the offsets asked for rise.
struct ByteOffsets<'a> {
    text: &'a str,
    bytes: usize,
    units: usize,
}

impl<'a> ByteOffsets<'a> {
    const fn new(text: &'a str) -> Self {
        Self {
            text,
            bytes: 0,
            units: 0,
        }
    }

    /// The byte offset of UTF-16 offset `units`, or `None` when it is past
    /// the end of the text or inside a surrogate pair.
    fn at(&mut self, units: usize) -> Option<usize> {
        if units < self.units {
            *self = Self::new(self.text);
        }
        for character in self.text[self.bytes..].chars() {
            if self.units >= units {
                break;
            }
            self.bytes += character.len_utf8();
            self.units += character.len_utf16();
        }
        (self.units == units).then_some(self.bytes)
    }
}

/// [`presentation_text_selection`] in UTF-16 code units.
pub fn presentation_text_selection_utf16(
    world: &World,
    state: &MountedUIInstance,
    element: Entity,
) -> Result<(usize, usize), UICommandError> {
    let (anchor, focus) = presentation_text_selection(world, state, element)?;
    let value = state.direct_text_content(world, element).unwrap_or_default();
    let units = |bytes: usize| value[..bytes].encode_utf16().count();
    Ok((units(anchor), units(focus)))
}

/// [`set_presentation_text_selection`] with offsets in UTF-16 code units.
pub fn set_presentation_text_selection_utf16(
    world: &mut World,
    state: &mut MountedUIInstance,
    element: Entity,
    anchor: usize,
    focus: usize,
) -> Result<bool, UICommandError> {
    let node = writable_text_field(world, state, element)?;
    let value = state.direct_text_content(world, node).unwrap_or_default();
    let mut offsets = ByteOffsets::new(&value);
    let mut at = |units| offsets.at(units).ok_or(UICommandError::WrongValueKind);
    let (anchor, focus) = (at(anchor)?, at(focus)?);
    set_presentation_text_selection(world, state, element, anchor, focus)
}

/// [`set_presentation_text_ranges`] with offsets in UTF-16 code units.
pub fn set_presentation_text_ranges_utf16(
    world: &mut World,
    state: &mut MountedUIInstance,
    element: Entity,
    ranges: &[(Range<usize>, &str)],
) -> Result<bool, UICommandError> {
    let node = writable_text_field(world, state, element)?;
    check::text_ranges(ranges.iter().map(|(source, _)| source))?;
    let value = state.direct_text_content(world, node).unwrap_or_default();
    let mut offsets = ByteOffsets::new(&value);
    let mut at = |units| offsets.at(units).ok_or(UICommandError::WrongValueKind);
    let ranges = ranges
        .iter()
        .map(|(source, class)| Ok((at(source.start)?..at(source.end)?, *class)))
        .collect::<Result<Vec<_>, UICommandError>>()?;
    set_presentation_text_ranges(world, state, element, &ranges)
}
