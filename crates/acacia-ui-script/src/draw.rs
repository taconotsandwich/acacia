//! Replacing a `<canvas>` element's draw list from its wire records.

use acacia_core::Color;
use acacia_ecs::World;
use acacia_events::u64_to_entity;
use acacia_ui_api::{UICommandDrawList, UICommandError, UIDrawRecord};

use super::arena::arena_slice;
use super::value::arena_text;
use acacia_ui_mount::MountedUIInstance;
use acacia_ui_mount::presentation::{UIDrawItem, replace_presentation_draw_list};

pub(super) fn replace(
    world: &mut World,
    state: &mut MountedUIInstance,
    args: UICommandDrawList,
    arena: &[u8],
) -> Result<bool, UICommandError> {
    let records = arena_slice(arena, args.records).ok_or(UICommandError::WrongValueKind)?;
    let items = records
        .into_iter()
        .map(|record| item(record, arena))
        .collect::<Result<Vec<_>, _>>()?;
    replace_presentation_draw_list(world, state, u64_to_entity(args.element), items)
}

fn item(record: UIDrawRecord, arena: &[u8]) -> Result<UIDrawItem, UICommandError> {
    Ok(UIDrawItem {
        kind: record.kind,
        fill_rule: record.fill_rule,
        bounds: record.bounds,
        fill: Color::new(record.fill[0], record.fill[1], record.fill[2], record.fill[3]),
        stroke: Color::new(record.stroke[0], record.stroke[1], record.stroke[2], record.stroke[3]),
        stroke_width: record.stroke_width,
        font_size: record.font_size,
        data: arena_text(arena, record.data)?.to_owned(),
    })
}
