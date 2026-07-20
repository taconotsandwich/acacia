use acacia_editor::state::ComponentArrayOp;

/// Recover the bare array field path from an inspector row's `field-key`. Header
/// rows already carry the bare name (`waypoints`); element rows carry an indexed
/// key (`waypoints[2]`) whose `[i]` suffix is stripped so both route to the same
/// array. Only a trailing `[...]` is removed, so indices on nested segments are
/// preserved.
pub(super) fn array_path_from_field_key(field_key: &str) -> &str {
    match field_key.rfind('[') {
        Some(open) if field_key.ends_with(']') => &field_key[..open],
        _ => field_key
            .find('[')
            .and_then(|open| {
                field_key
                    .get(open..)?
                    .find("].")
                    .map(|_| &field_key[..open])
            })
            .unwrap_or(field_key),
    }
}

/// Map an inspector array-button op string + element index onto a
/// [`ComponentArrayOp`]. "insert" appends (index ignored); "remove" removes the
/// element at `index`; "move-up"/"move-down" shift it by one. Move-up at index 0
/// is a no-op (returns `None`) so the row's top element cannot move off the top;
/// move-down past the last element is left to the session, which rejects an
/// out-of-range `to` and reports it (the array length is not known here). An
/// unknown op or a negative index for a positional op returns `None`.
pub(super) fn component_array_op_from(op: &str, index: i32) -> Option<ComponentArrayOp> {
    match op {
        "insert" => Some(ComponentArrayOp::Insert),
        "remove" if index >= 0 => Some(ComponentArrayOp::Remove(index as usize)),
        "move-up" if index > 0 => Some(ComponentArrayOp::Move {
            from: index as usize,
            to: (index - 1) as usize,
        }),
        "move-down" if index >= 0 => Some(ComponentArrayOp::Move {
            from: index as usize,
            to: (index + 1) as usize,
        }),
        _ => None,
    }
}

/// Decode whether `bit` (0-31) is set in a decimal `u32` layer-mask string. Kept
/// in Rust because Slint `int` is `i32` and cannot represent the high bit of a
/// `u32` mask; the inspector checklist seeds each checkbox through this query. A
/// malformed mask reads as all-clear, and an out-of-range bit is never set.
pub(super) fn layer_mask_bit_set(raw_mask: &str, bit: i32) -> bool {
    if !(0..32).contains(&bit) {
        return false;
    }
    let mask = raw_mask.trim().parse::<u32>().unwrap_or(0);
    mask & (1u32 << bit) != 0
}

/// Compose the "Marked: \<name\>" cue shown after the reparent source is set,
/// falling back to a generic label when the node has no display name.
pub(super) fn reparent_mark_status(selected_name: &str) -> String {
    if selected_name.is_empty() {
        "Marked: (unnamed node)".to_string()
    } else {
        format!("Marked: {selected_name}")
    }
}

/// Compose a `FieldEditorRow`'s `row-stamp` identity from Rust, matching
/// `inspector.slint`'s `row-stamp` property exactly (target id + target-type +
/// component + field-key + raw-value) so a field widget's own `commit-stamp`
/// compares equal to the stamp a failed commit reports. `raw-value` is always
/// empty here: only text-committed rows (transform/component/script/asset
/// scalar fields) reach the commit paths that report an error, never
/// asset/node reference rows, which commit through a picker selection instead
/// of typed text.
pub(super) fn inspector_row_stamp(
    target_id: &str,
    target_type: &str,
    component: &str,
    field_key: &str,
) -> String {
    format!("{target_id}\n{target_type}\n{component}\n{field_key}\n")
}
