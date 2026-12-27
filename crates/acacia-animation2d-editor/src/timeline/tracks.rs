//! Editor descriptors for the four 2D animation timeline tracks:
//! `Animator2DTrack`, `Animator2DSkin`, `Animator2DSlot`, and
//! `AnimationOverride2D`.

use acacia_editor::state::InspectorField;
use acacia_timeline_editor::project::{TimelineClipContext, TimelineTrackDescriptor, TimelineTrackError};

const CLIP_ASSET_TYPE: &str = "acacia.animation2d.animationclip2d";
const SKIN_ASSET_TYPE: &str = "acacia.animation2d.skin2d";

const FIELD_CLIP: &str = "clip";
const FIELD_TRACK: &str = "track";
const FIELD_LOOPED: &str = "looped";
const FIELD_MIX_BLEND: &str = "mix_blend";
const FIELD_SPEED: &str = "speed";
const FIELD_FADE_IN: &str = "fade_in";
const FIELD_FADE_OUT: &str = "fade_out";
const FIELD_SKIN: &str = "skin";
const FIELD_SLOT: &str = "slot";
const FIELD_ATTACHMENT: &str = "attachment";
const FIELD_TINT: &str = "tint";
const FIELD_PARAMETER: &str = "parameter";

pub(super) struct Animator2DTrackDescriptor;

impl TimelineTrackDescriptor for Animator2DTrackDescriptor {
    fn type_name(&self) -> &str {
        "Animator2DTrack"
    }

    fn new_clip(&self, _context: &TimelineClipContext<'_>) -> Result<toml_edit::Table, TimelineTrackError> {
        let mut clip = toml_edit::Table::new();
        clip[FIELD_CLIP] = toml_edit::value("");
        clip[FIELD_TRACK] = toml_edit::value(0i64);
        clip[FIELD_LOOPED] = toml_edit::value(false);
        clip[FIELD_MIX_BLEND] = toml_edit::value("Replace");
        clip[FIELD_SPEED] = toml_edit::value(1.0);
        clip[FIELD_FADE_IN] = toml_edit::value(0.0);
        clip[FIELD_FADE_OUT] = toml_edit::value(0.0);
        Ok(clip)
    }

    fn edit_clip(&self, clip: &mut toml_edit::Table, field: &str, value: &str) -> Result<(), TimelineTrackError> {
        match field {
            FIELD_CLIP => clip[FIELD_CLIP] = toml_edit::value(value.trim()),
            FIELD_TRACK => clip[FIELD_TRACK] = toml_edit::value(parse_non_neg_i64(FIELD_TRACK, value)?),
            FIELD_LOOPED => clip[FIELD_LOOPED] = toml_edit::value(parse_bool(FIELD_LOOPED, value)?),
            FIELD_MIX_BLEND => {
                let normalized = value.trim();
                if !matches!(normalized, "Setup" | "First" | "Replace" | "Add") {
                    return Err(TimelineTrackError::InvalidFieldValue {
                        field: FIELD_MIX_BLEND.to_owned(),
                        value: value.to_owned(),
                        reason: "expected Setup, First, Replace, or Add".to_owned(),
                    });
                }
                clip[FIELD_MIX_BLEND] = toml_edit::value(normalized);
            }
            FIELD_SPEED => clip[FIELD_SPEED] = toml_edit::value(parse_non_neg_f64(FIELD_SPEED, value)?),
            FIELD_FADE_IN => clip[FIELD_FADE_IN] = toml_edit::value(parse_non_neg_f64(FIELD_FADE_IN, value)?),
            FIELD_FADE_OUT => clip[FIELD_FADE_OUT] = toml_edit::value(parse_non_neg_f64(FIELD_FADE_OUT, value)?),
            _ => {
                return Err(TimelineTrackError::UnknownField {
                    field: field.to_owned(),
                });
            }
        }
        Ok(())
    }

    fn clip_fields(&self, clip: &acacia_binary::Table) -> Vec<InspectorField> {
        let clip_ref = str_field(clip, FIELD_CLIP);
        let track = int_field(clip, FIELD_TRACK, 0);
        let looped = bool_field(clip, FIELD_LOOPED, false);
        let mix_blend = str_field_or(clip, FIELD_MIX_BLEND, "Replace");
        let speed = float_field(clip, FIELD_SPEED, 1.0);
        let fade_in = float_field(clip, FIELD_FADE_IN, 0.0);
        let fade_out = float_field(clip, FIELD_FADE_OUT, 0.0);

        let mut clip_row = InspectorField::new("", "Clip", clip_ref);
        clip_row.editable = true;
        clip_row.field_key = FIELD_CLIP.to_owned();
        clip_row.editor_kind = "asset".to_owned();
        clip_row.asset_type = Some(CLIP_ASSET_TYPE.to_owned());

        vec![
            clip_row,
            editable_text("Track", FIELD_TRACK, track.to_string()),
            editable_text("Looped", FIELD_LOOPED, looped.to_string()),
            editable_text("Mix Blend", FIELD_MIX_BLEND, mix_blend.to_owned()),
            editable_text("Speed", FIELD_SPEED, speed.to_string()),
            editable_text("Fade In", FIELD_FADE_IN, fade_in.to_string()),
            editable_text("Fade Out", FIELD_FADE_OUT, fade_out.to_string()),
        ]
    }

    fn sample_clip(&self, clip: &acacia_binary::Table, local_time: f32) -> Option<String> {
        let clip_ref = str_field(clip, FIELD_CLIP);
        (!clip_ref.is_empty()).then(|| format!("{clip_ref}@{local_time:.3}"))
    }
}

pub(super) struct Animator2DSkinDescriptor;

impl TimelineTrackDescriptor for Animator2DSkinDescriptor {
    fn type_name(&self) -> &str {
        "Animator2DSkin"
    }

    fn new_clip(&self, _context: &TimelineClipContext<'_>) -> Result<toml_edit::Table, TimelineTrackError> {
        let mut clip = toml_edit::Table::new();
        clip[FIELD_SKIN] = toml_edit::value("");
        Ok(clip)
    }

    fn edit_clip(&self, clip: &mut toml_edit::Table, field: &str, value: &str) -> Result<(), TimelineTrackError> {
        match field {
            FIELD_SKIN => clip[FIELD_SKIN] = toml_edit::value(value.trim()),
            _ => {
                return Err(TimelineTrackError::UnknownField {
                    field: field.to_owned(),
                });
            }
        }
        Ok(())
    }

    fn clip_fields(&self, clip: &acacia_binary::Table) -> Vec<InspectorField> {
        let skin = str_field(clip, FIELD_SKIN);
        let mut skin_row = InspectorField::new("", "Skin", skin);
        skin_row.editable = true;
        skin_row.field_key = FIELD_SKIN.to_owned();
        skin_row.editor_kind = "asset".to_owned();
        skin_row.asset_type = Some(SKIN_ASSET_TYPE.to_owned());
        vec![skin_row]
    }

    fn sample_clip(&self, clip: &acacia_binary::Table, _local_time: f32) -> Option<String> {
        let skin = str_field(clip, FIELD_SKIN);
        (!skin.is_empty()).then(|| skin.to_owned())
    }
}

pub(super) struct Animator2DSlotDescriptor;

impl TimelineTrackDescriptor for Animator2DSlotDescriptor {
    fn type_name(&self) -> &str {
        "Animator2DSlot"
    }

    fn new_clip(&self, _context: &TimelineClipContext<'_>) -> Result<toml_edit::Table, TimelineTrackError> {
        let mut clip = toml_edit::Table::new();
        clip[FIELD_SLOT] = toml_edit::value("");
        clip[FIELD_ATTACHMENT] = toml_edit::value("");
        Ok(clip)
    }

    fn edit_clip(&self, clip: &mut toml_edit::Table, field: &str, value: &str) -> Result<(), TimelineTrackError> {
        match field {
            FIELD_SLOT => clip[FIELD_SLOT] = toml_edit::value(value.trim()),
            FIELD_ATTACHMENT => clip[FIELD_ATTACHMENT] = toml_edit::value(value.trim()),
            FIELD_TINT => {
                let trimmed = value.trim();
                if trimmed.is_empty() {
                    clip.remove(FIELD_TINT);
                } else {
                    let rgba = parse_rgba(trimmed)?;
                    let mut arr = toml_edit::Array::new();
                    for channel in rgba {
                        arr.push(channel);
                    }
                    clip[FIELD_TINT] = toml_edit::value(arr);
                }
            }
            _ => {
                return Err(TimelineTrackError::UnknownField {
                    field: field.to_owned(),
                });
            }
        }
        Ok(())
    }

    fn clip_fields(&self, clip: &acacia_binary::Table) -> Vec<InspectorField> {
        let slot = str_field(clip, FIELD_SLOT);
        let attachment = str_field(clip, FIELD_ATTACHMENT);
        let tint = clip
            .get(FIELD_TINT)
            .and_then(|value| value.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_float().or_else(|| item.as_integer().map(|v| v as f64)))
                    .map(|channel| channel.to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            })
            .unwrap_or_default();

        vec![
            editable_text("Slot", FIELD_SLOT, slot.to_owned()),
            editable_text("Attachment", FIELD_ATTACHMENT, attachment.to_owned()),
            editable_text("Tint (r,g,b,a)", FIELD_TINT, tint),
        ]
    }

    fn sample_clip(&self, clip: &acacia_binary::Table, _local_time: f32) -> Option<String> {
        let slot = str_field(clip, FIELD_SLOT);
        (!slot.is_empty()).then(|| format!("{slot}={}", str_field(clip, FIELD_ATTACHMENT)))
    }
}

pub(super) struct AnimationOverride2DDescriptor;

impl TimelineTrackDescriptor for AnimationOverride2DDescriptor {
    fn type_name(&self) -> &str {
        "AnimationOverride2D"
    }

    fn new_clip(&self, _context: &TimelineClipContext<'_>) -> Result<toml_edit::Table, TimelineTrackError> {
        let mut clip = toml_edit::Table::new();
        clip[FIELD_PARAMETER] = toml_edit::value("");
        Ok(clip)
    }

    fn edit_clip(&self, clip: &mut toml_edit::Table, field: &str, value: &str) -> Result<(), TimelineTrackError> {
        match field {
            FIELD_PARAMETER => {
                let trimmed = value.trim();
                if trimmed.is_empty() {
                    return Err(TimelineTrackError::InvalidFieldValue {
                        field: FIELD_PARAMETER.to_owned(),
                        value: value.to_owned(),
                        reason: "parameter name must not be empty".to_owned(),
                    });
                }
                clip[FIELD_PARAMETER] = toml_edit::value(trimmed);
            }
            _ => {
                return Err(TimelineTrackError::UnknownField {
                    field: field.to_owned(),
                });
            }
        }
        Ok(())
    }

    fn clip_fields(&self, clip: &acacia_binary::Table) -> Vec<InspectorField> {
        vec![editable_text(
            "Parameter",
            FIELD_PARAMETER,
            str_field(clip, FIELD_PARAMETER).to_owned(),
        )]
    }

    fn sample_clip(&self, clip: &acacia_binary::Table, local_time: f32) -> Option<String> {
        let param = str_field(clip, FIELD_PARAMETER);
        (!param.is_empty()).then(|| format!("{param}@{local_time:.3}"))
    }
}

fn editable_text(label: &str, key: &str, value: String) -> InspectorField {
    let mut row = InspectorField::new("", label, value);
    row.editable = true;
    row.field_key = key.to_owned();
    row.editor_kind = "text".to_owned();
    row
}

fn str_field<'a>(table: &'a acacia_binary::Table, key: &str) -> &'a str {
    table.get(key).and_then(|v| v.as_str()).unwrap_or_default()
}

fn str_field_or<'a>(table: &'a acacia_binary::Table, key: &str, default: &'a str) -> &'a str {
    table.get(key).and_then(|v| v.as_str()).unwrap_or(default)
}

fn int_field(table: &acacia_binary::Table, key: &str, default: i64) -> i64 {
    table.get(key).and_then(|v| v.as_integer()).unwrap_or(default)
}

fn bool_field(table: &acacia_binary::Table, key: &str, default: bool) -> bool {
    table.get(key).and_then(|v| v.as_bool()).unwrap_or(default)
}

fn float_field(table: &acacia_binary::Table, key: &str, default: f64) -> f64 {
    table
        .get(key)
        .and_then(|v| v.as_float().or_else(|| v.as_integer().map(|i| i as f64)))
        .unwrap_or(default)
}

fn parse_non_neg_i64(field: &str, value: &str) -> Result<i64, TimelineTrackError> {
    value
        .trim()
        .parse::<i64>()
        .ok()
        .filter(|v| *v >= 0)
        .ok_or_else(|| TimelineTrackError::InvalidFieldValue {
            field: field.to_owned(),
            value: value.to_owned(),
            reason: "expected an integer >= 0".to_owned(),
        })
}

fn parse_bool(field: &str, value: &str) -> Result<bool, TimelineTrackError> {
    match value.trim() {
        "true" | "1" => Ok(true),
        "false" | "0" => Ok(false),
        _ => Err(TimelineTrackError::InvalidFieldValue {
            field: field.to_owned(),
            value: value.to_owned(),
            reason: "expected true or false".to_owned(),
        }),
    }
}

fn parse_non_neg_f64(field: &str, value: &str) -> Result<f64, TimelineTrackError> {
    value
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v >= 0.0)
        .ok_or_else(|| TimelineTrackError::InvalidFieldValue {
            field: field.to_owned(),
            value: value.to_owned(),
            reason: "expected a finite number >= 0".to_owned(),
        })
}

fn parse_rgba(value: &str) -> Result<[f64; 4], TimelineTrackError> {
    let parts: Vec<&str> = value.split(',').map(str::trim).collect();
    if parts.len() != 4 {
        return Err(TimelineTrackError::InvalidFieldValue {
            field: FIELD_TINT.to_owned(),
            value: value.to_owned(),
            reason: "expected 4 comma-separated channels (r,g,b,a) in 0..=1".to_owned(),
        });
    }
    let mut out = [1.0f64; 4];
    for (idx, part) in parts.iter().enumerate() {
        let parsed = part
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && (0.0..=1.0).contains(v))
            .ok_or_else(|| TimelineTrackError::InvalidFieldValue {
                field: FIELD_TINT.to_owned(),
                value: value.to_owned(),
                reason: "tint channels must be finite numbers in 0..=1".to_owned(),
            })?;
        out[idx] = parsed;
    }
    Ok(out)
}
