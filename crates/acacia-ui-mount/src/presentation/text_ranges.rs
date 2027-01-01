//! The runs of a text field's value a script draws in classes of their own.

use std::ops::Range;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_text::ClassedRange;
use acacia_ui_api::UICommandError;
use acacia_ui_layout::DirtyFlags;
use acacia_ui_style::resolve_range_class;

use super::writable_text_field;
use crate::MountedUIInstance;
use crate::components::UIControlState;

pub fn set_presentation_text_ranges(
    world: &mut World,
    state: &mut MountedUIInstance,
    element: Entity,
    ranges: &[(Range<usize>, &str)],
) -> Result<bool, UICommandError> {
    let node = writable_text_field(world, state, element)?;
    super::check::text_ranges(ranges.iter().map(|(source, _)| source))?;
    let value = state.direct_text_content(world, node).unwrap_or_default();
    let mut classed = Vec::with_capacity(ranges.len());
    for (source, class) in ranges {
        if !value.is_char_boundary(source.start) || !value.is_char_boundary(source.end) {
            return Err(UICommandError::WrongValueKind);
        }
        let class = resolve_range_class(&state.stylesheets, class).map_err(|error| {
            tracing::warn!("text-ranges refused: {error}");
            UICommandError::WrongValueKind
        })?;
        classed.push(ClassedRange {
            source: source.clone(),
            class,
        });
    }
    let changed = {
        let Some(mut control) = world.get_component_mut::<UIControlState>(node) else {
            return Err(crate::UIHandleRefusal::Stale.into());
        };
        if control.text_ranges == classed {
            false
        } else {
            control.text_ranges = classed;
            true
        }
    };
    if changed {
        state.mark_dirty_slot(world, node, DirtyFlags::LAYOUT_DIRTY | DirtyFlags::PAINT_DIRTY);
    }
    Ok(changed)
}
