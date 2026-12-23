use crate::state::InspectorField;
use acacia_editor_theme::Rgba8;

use super::InspectorRow;

pub fn color_channel_parts(name: &str) -> Option<(&str, char)> {
    let (prefix, channel) = name.split_at(name.len().checked_sub(1)?);
    let channel = channel.chars().next()?;
    if prefix.is_empty() || !matches!(channel, 'R' | 'G' | 'B' | 'A') {
        return None;
    }
    Some((prefix, channel))
}

pub fn find_color_channel<'a>(
    fields: &'a [&'a InspectorField],
    prefix: &str,
    channel: char,
) -> Option<&'a InspectorField> {
    fields.iter().copied().find(|field| {
        color_channel_parts(&field.name)
            .map(|(candidate, candidate_channel)| candidate == prefix && candidate_channel == channel)
            .unwrap_or(false)
    })
}

pub fn rgba_row(prefix: &str, fields: &[&InspectorField]) -> Option<InspectorRow> {
    let r = find_color_channel(fields, prefix, 'R')?;
    let g = find_color_channel(fields, prefix, 'G')?;
    let b = find_color_channel(fields, prefix, 'B')?;
    let a = find_color_channel(fields, prefix, 'A')?;
    let value = format!("{}, {}, {}, {}", r.value, g.value, b.value, a.value);
    let editable = r.editable && g.editable && b.editable && a.editable;
    Some(InspectorRow {
        key: String::new(),
        stamp: String::new(),
        group: String::from(r.group.as_str()),
        name: String::from(prefix),
        value: String::from(value.as_str()),
        editable,
        field_key: String::from(r.field_key.as_str()),
        component: String::from(r.component.as_str()),
        editor_kind: String::from("rgba"),
        script: r.is_script,
        variants: Vec::new(),
        option_values: Vec::new(),
        value_x: String::from(r.value.as_str()),
        value_y: String::from(g.value.as_str()),
        value_z: String::from(b.value.as_str()),
        value_w: String::from(a.value.as_str()),
        field_key_x: String::from(r.field_key.as_str()),
        field_key_y: String::from(g.field_key.as_str()),
        field_key_z: String::from(b.field_key.as_str()),
        field_key_w: String::from(a.field_key.as_str()),
        swatch_color: rgba_swatch(&r.value, &g.value, &b.value, &a.value),
        raw_value: String::new(),
        selected_index: -1,
        is_overridden: r.is_overridden || g.is_overridden || b.is_overridden || a.is_overridden,
        revert_value: String::new(),
        is_modified: false,
        collapsed: false,
        is_removable: false,
        enabled: true,
        enableable: false,
        // A merged packed-RGBA row is never an array element.
        array_index: -1,
        fixed_size: false,
        // A packed-RGBA row is never an asset reference.
        asset_type: String::new(),
        icon_token: String::new(),
        icon_path: String::new(),
        help_url: String::new(),
        hints: r.hints.clone(),
        diagnostic: String::new(),
        outside_role: None,
    })
}

/// Parse a "r, g, b[, a]" color field into an RGBA swatch. Components are 0..1
/// floats split on commas or whitespace; a 3-component value implies alpha 1.0.
/// Empty or malformed input yields a fully transparent color so a broken value
/// is visibly distinct from an opaque one rather than silently wrong.
pub fn parse_swatch_color(value: &str) -> Rgba8 {
    let parts = value
        .split([',', ' '])
        .filter(|part| !part.trim().is_empty())
        .collect::<Vec<_>>();
    if parts.len() != 3 && parts.len() != 4 {
        return Rgba8::new(0, 0, 0, 0);
    }
    let mut channels = [0.0_f32; 4];
    channels[3] = 1.0;
    for (slot, part) in channels.iter_mut().zip(parts.iter()) {
        match part.trim().parse::<f32>() {
            Ok(parsed) => *slot = parsed,
            Err(_) => return Rgba8::new(0, 0, 0, 0),
        }
    }
    Rgba8::new(
        channel(channels[0]),
        channel(channels[1]),
        channel(channels[2]),
        channel(channels[3]),
    )
}

pub fn rgba_swatch(r: &str, g: &str, b: &str, a: &str) -> Rgba8 {
    parse_swatch_color(&format!("{r}, {g}, {b}, {a}"))
}

fn channel(value: f32) -> u8 {
    (value * 255.0).round() as u8
}
