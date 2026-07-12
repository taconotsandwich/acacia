use acacia_editor::state::InspectorField;
use slint::{Color, SharedString};

use crate::InspectorRow;

use super::super::vec_model;

pub(super) fn color_channel_parts(name: &str) -> Option<(&str, char)> {
    let (prefix, channel) = name.split_at(name.len().checked_sub(1)?);
    let channel = channel.chars().next()?;
    if prefix.is_empty() || !matches!(channel, 'R' | 'G' | 'B' | 'A') {
        return None;
    }
    Some((prefix, channel))
}

pub(super) fn find_color_channel<'a>(
    fields: &'a [&'a InspectorField],
    prefix: &str,
    channel: char,
) -> Option<&'a InspectorField> {
    fields.iter().copied().find(|field| {
        color_channel_parts(&field.name)
            .map(|(candidate, candidate_channel)| {
                candidate == prefix && candidate_channel == channel
            })
            .unwrap_or(false)
    })
}

pub(super) fn rgba_row(prefix: &str, fields: &[&InspectorField]) -> Option<InspectorRow> {
    let r = find_color_channel(fields, prefix, 'R')?;
    let g = find_color_channel(fields, prefix, 'G')?;
    let b = find_color_channel(fields, prefix, 'B')?;
    let a = find_color_channel(fields, prefix, 'A')?;
    let value = format!("{}, {}, {}, {}", r.value, g.value, b.value, a.value);
    let editable = r.editable && g.editable && b.editable && a.editable;
    Some(InspectorRow {
        group: SharedString::from(r.group.as_str()),
        name: SharedString::from(prefix),
        value: SharedString::from(value.as_str()),
        editable,
        field_key: SharedString::from(r.field_key.as_str()),
        component: SharedString::from(r.component.as_str()),
        editor_kind: SharedString::from("rgba"),
        script: r.is_script,
        variants: vec_model(Vec::new()),
        option_values: vec_model(Vec::new()),
        value_x: SharedString::from(r.value.as_str()),
        value_y: SharedString::from(g.value.as_str()),
        value_z: SharedString::from(b.value.as_str()),
        value_w: SharedString::from(a.value.as_str()),
        field_key_x: SharedString::from(r.field_key.as_str()),
        field_key_y: SharedString::from(g.field_key.as_str()),
        field_key_z: SharedString::from(b.field_key.as_str()),
        field_key_w: SharedString::from(a.field_key.as_str()),
        swatch_color: rgba_swatch(&r.value, &g.value, &b.value, &a.value),
        raw_value: SharedString::new(),
        selected_index: -1,
        is_overridden: r.is_overridden || g.is_overridden || b.is_overridden || a.is_overridden,
        revert_value: SharedString::new(),
        is_modified: false,
        collapsed: false,
        is_removable: false,
        enabled: true,
        // A merged packed-RGBA row is never an array element.
        array_index: -1,
        fixed_size: false,
        // A packed-RGBA row is never an asset reference.
        asset_type: SharedString::new(),
        icon_token: SharedString::new(),
    })
}

/// Parse a "r, g, b[, a]" color field into a Slint color. Components are 0..1
/// floats split on commas or whitespace; a 3-component value implies alpha 1.0.
/// Empty or malformed input yields a fully transparent color so a broken value
/// is visibly distinct from an opaque one rather than silently wrong.
pub fn parse_swatch_color(value: &str) -> Color {
    let parts = value
        .split([',', ' '])
        .filter(|part| !part.trim().is_empty())
        .collect::<Vec<_>>();
    if parts.len() != 3 && parts.len() != 4 {
        return Color::from_argb_u8(0, 0, 0, 0);
    }
    let mut channels = [0.0_f32; 4];
    channels[3] = 1.0;
    for (slot, part) in channels.iter_mut().zip(parts.iter()) {
        match part.trim().parse::<f32>() {
            Ok(parsed) => *slot = parsed,
            Err(_) => return Color::from_argb_u8(0, 0, 0, 0),
        }
    }
    Color::from_argb_f32(channels[3], channels[0], channels[1], channels[2])
}

pub(super) fn rgba_swatch(r: &str, g: &str, b: &str, a: &str) -> Color {
    parse_swatch_color(&format!("{r}, {g}, {b}, {a}"))
}
