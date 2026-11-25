//! Derived node descriptors and codecs for the audio components.
//!
//! The listeners author their own field list, so `#[derive(NodeComponent)]` on
//! the component describes them, and only the keys whose accepted input the
//! leaf conversions do not reproduce stay written out, in [`listener`].
//! Each source is a one-field wrapper around [`AudioSourceSettings`]. The
//! shared [`AudioSourceSettingsFields`] adapter flattens the authored settings
//! directly into the component table and reconstructs the runtime-only fields
//! while decoding.

use acacia_api_desc as desc;
use acacia_binary::{Table, Value};
use acacia_core::AssetId;
use acacia_loader::Handle;
use acacia_node::{DescriptorFieldGroup, NodeComponentRegistry, NodeError};

#[cfg(feature = "dimension-2d")]
use crate::components::AudioSource2D;
#[cfg(feature = "dimension-3d")]
use crate::components::AudioSource3D;
use crate::components::AudioSourceSettings;
use acacia_audio_core::{AudioClip, BusId};
use acacia_audio_spatial::spatial::attenuation::AttenuationModel;

pub mod listener;

#[cfg(feature = "dimension-2d")]
pub use listener::register_audio_listener2d_descriptor;
#[cfg(feature = "dimension-3d")]
pub use listener::register_audio_listener3d_descriptor;

#[cfg(feature = "dimension-3d")]
pub fn register_audio_source3d_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(AudioSource3D::node_component_registration());
}

#[cfg(feature = "dimension-2d")]
pub fn register_audio_source2d_descriptor(registry: &mut NodeComponentRegistry) {
    registry.register_custom(AudioSource2D::node_component_registration());
}

/// The authored keys flattened out of an [`AudioSourceSettings`] value.
pub(crate) struct AudioSourceSettingsFields;

impl DescriptorFieldGroup for AudioSourceSettingsFields {
    type Value = AudioSourceSettings;

    fn group_fields(_field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        vec![
            field("ListenerMask", "Listener Mask", desc::FieldType::U32),
            field(
                "ListenerBlend",
                "Listener Blend",
                desc::enum_field_type!(vec!["Nearest".into(), "Weighted".into()]),
            ),
            field(
                "Sound",
                "Sound",
                desc::FieldType::AssetRef { asset_type: None },
            ),
            field("Bus", "Bus", desc::FieldType::U32),
            field("Volume", "Volume", desc::FieldType::F32),
            field("PlaybackRate", "Playback Rate", desc::FieldType::F32),
            field("Tempo", "Tempo", desc::FieldType::F32),
            field(
                "TransposeSemitones",
                "Transpose Semitones",
                desc::FieldType::F32,
            ),
            field(
                "TimeStretchQuality",
                "Time Stretch Quality",
                desc::enum_field_type!(vec![
                    "LowLatency".to_string(),
                    "Balanced".to_string(),
                    "HighQuality".to_string(),
                ]),
            ),
            field("Pan", "Pan", desc::FieldType::F32),
            field("ConeEnabled", "Directional Cone", desc::FieldType::Bool),
            field("ConeInnerAngle", "Inner Angle", desc::FieldType::F32),
            field("ConeOuterAngle", "Outer Angle", desc::FieldType::F32),
            field("ConeOuterGain", "Outer Gain", desc::FieldType::F32),
            field("Occlusion", "Occlusion", desc::FieldType::F32),
            field("Obstruction", "Obstruction", desc::FieldType::F32),
            field("MinDistance", "Min Distance", desc::FieldType::F32),
            field("MaxDistance", "Max Distance", desc::FieldType::F32),
            field(
                "AttenuationModel",
                "Attenuation Model",
                desc::enum_field_type!(vec![
                    "Linear".to_string(),
                    "Inverse".to_string(),
                    "InverseSquared".to_string(),
                    "Logarithmic".to_string(),
                    "Custom".to_string(),
                ]),
            ),
            field("LoopEnabled", "Loop Enabled", desc::FieldType::Bool),
            field("PlayOnStart", "Play On Start", desc::FieldType::Bool),
        ]
    }

    fn encode_group(value: &Self::Value, _field: &str, table: &mut Table) {
        table.insert(
            "ListenerMask".into(),
            Value::Integer(i64::from(value.listeners.mask)),
        );
        table.insert(
            "ListenerBlend".into(),
            Value::String(
                match value.listeners.blend {
                    acacia_audio_spatial::spatial::listeners::ListenerBlend::Nearest => "Nearest",
                    acacia_audio_spatial::spatial::listeners::ListenerBlend::Weighted => "Weighted",
                }
                .into(),
            ),
        );
        if let Some(sound_id) = value.sound_id {
            table.insert("Sound".to_string(), Value::String(sound_id.to_string()));
        }
        table.insert("Bus".to_string(), Value::Integer(value.bus.0 as i64));
        table.insert("Volume".to_string(), Value::Float(value.volume as f64));
        table.insert(
            "PlaybackRate".to_string(),
            Value::Float(value.playback_rate as f64),
        );
        table.insert("Pan".to_string(), Value::Float(value.pan as f64));
        table.insert(
            "Tempo".into(),
            Value::Float(f64::from(value.time_stretch.tempo)),
        );
        table.insert(
            "TransposeSemitones".into(),
            Value::Float(f64::from(value.time_stretch.transpose_semitones)),
        );
        table.insert(
            "TimeStretchQuality".into(),
            Value::String(
                match value.time_stretch.quality {
                    acacia_audio_voice::voice::time_stretch::TimeStretchQuality::LowLatency => {
                        "LowLatency"
                    }
                    acacia_audio_voice::voice::time_stretch::TimeStretchQuality::Balanced => {
                        "Balanced"
                    }
                    acacia_audio_voice::voice::time_stretch::TimeStretchQuality::HighQuality => {
                        "HighQuality"
                    }
                }
                .into(),
            ),
        );
        table.insert("ConeEnabled".into(), Value::Boolean(value.cone.is_some()));
        let cone = value.cone.unwrap_or_default();
        for (key, value) in [
            ("ConeInnerAngle", cone.inner_angle),
            ("ConeOuterAngle", cone.outer_angle),
            ("ConeOuterGain", cone.outer_gain),
            ("Occlusion", value.occlusion.occlusion),
            ("Obstruction", value.occlusion.obstruction),
        ] {
            table.insert(key.into(), Value::Float(f64::from(value)));
        }
        table.insert(
            "MinDistance".to_string(),
            Value::Float(value.min_distance as f64),
        );
        table.insert(
            "MaxDistance".to_string(),
            Value::Float(value.max_distance as f64),
        );
        table.insert(
            "AttenuationModel".to_string(),
            Value::String(attenuation_model_to_str(&value.attenuation_model).to_string()),
        );
        table.insert(
            "LoopEnabled".to_string(),
            Value::Boolean(value.loop_enabled),
        );
        table.insert(
            "PlayOnStart".to_string(),
            Value::Boolean(value.play_on_start),
        );
    }

    fn decode_group(
        component: &str,
        _field: &str,
        table: &Table,
    ) -> Result<Self::Value, NodeError> {
        let sound_id = optional_asset_id_field(component, table, "Sound")?;
        let sound = sound_id.map(Handle::<AudioClip>::new);
        Ok(AudioSourceSettings {
            listeners: listener_selection(component, table)?,
            sound_id,
            sound,
            instances: Vec::new(),
            bus: BusId(u32_field(component, table, "Bus", 0)?),
            volume: f32_field(component, table, "Volume", 1.0)?,
            playback_rate: f32_field(component, table, "PlaybackRate", 1.0)?,
            time_stretch: time_stretch_field(component, table)?,
            pan: f32_field(component, table, "Pan", 0.0)?,
            min_distance: f32_field(component, table, "MinDistance", 1.0)?,
            max_distance: f32_field(component, table, "MaxDistance", 100.0)?,
            attenuation_model: attenuation_model_field(component, table)?,
            cone: if bool_field(component, table, "ConeEnabled", false)? {
                Some(acacia_audio_spatial::spatial::cone::DirectionalCone {
                    inner_angle: f32_field(component, table, "ConeInnerAngle", 360.0)?,
                    outer_angle: f32_field(component, table, "ConeOuterAngle", 360.0)?,
                    outer_gain: f32_field(component, table, "ConeOuterGain", 1.0)?,
                    ..Default::default()
                })
            } else {
                None
            },
            occlusion: acacia_audio_spatial::spatial::occlusion::OcclusionParams {
                occlusion: f32_field(component, table, "Occlusion", 0.0)?,
                obstruction: f32_field(component, table, "Obstruction", 0.0)?,
            },
            loop_enabled: bool_field(component, table, "LoopEnabled", false)?,
            play_on_start: bool_field(component, table, "PlayOnStart", false)?,
        })
    }
}

fn field(
    name: &'static str,
    _display_name: &'static str,
    ty: desc::FieldType,
) -> desc::FieldDescriptor {
    desc::field_descriptor!(name, _display_name, ty)
}

fn listener_selection(
    component: &str,
    table: &Table,
) -> Result<acacia_audio_spatial::spatial::listeners::ListenerSelection, NodeError> {
    let mask = u8::try_from(u32_field(component, table, "ListenerMask", 255)?)
        .map_err(|_| component_error(component, "ListenerMask must be in 0..=255"))?;
    let blend = match string_field(component, table, "ListenerBlend", "Nearest")? {
        "Nearest" => acacia_audio_spatial::spatial::listeners::ListenerBlend::Nearest,
        "Weighted" => acacia_audio_spatial::spatial::listeners::ListenerBlend::Weighted,
        _ => {
            return Err(component_error(
                component,
                "ListenerBlend must be Nearest or Weighted",
            ));
        }
    };
    Ok(acacia_audio_spatial::spatial::listeners::ListenerSelection { mask, blend })
}

fn time_stretch_field(
    component: &str,
    table: &Table,
) -> Result<acacia_audio_voice::voice::time_stretch::TimeStretchOptions, NodeError> {
    let quality = match string_field(component, table, "TimeStretchQuality", "Balanced")? {
        "LowLatency" => acacia_audio_voice::voice::time_stretch::TimeStretchQuality::LowLatency,
        "Balanced" => acacia_audio_voice::voice::time_stretch::TimeStretchQuality::Balanced,
        "HighQuality" => acacia_audio_voice::voice::time_stretch::TimeStretchQuality::HighQuality,
        other => {
            return Err(component_error(
                component,
                format!("invalid TimeStretchQuality '{other}'"),
            ));
        }
    };
    let options = acacia_audio_voice::voice::time_stretch::TimeStretchOptions {
        tempo: f32_field(component, table, "Tempo", 1.0)?,
        transpose_semitones: f32_field(component, table, "TransposeSemitones", 0.0)?,
        quality,
    };
    options
        .validate()
        .map_err(|error| component_error(component, error.to_string()))?;
    Ok(options)
}

fn attenuation_model_to_str(model: &AttenuationModel) -> &'static str {
    match model {
        AttenuationModel::Linear => "Linear",
        AttenuationModel::Inverse => "Inverse",
        AttenuationModel::InverseSquared => "InverseSquared",
        AttenuationModel::Logarithmic => "Logarithmic",
        AttenuationModel::Custom { .. } => "Custom",
    }
}

fn attenuation_model_from_str(value: &str) -> Option<AttenuationModel> {
    match value {
        "Linear" => Some(AttenuationModel::Linear),
        "Inverse" => Some(AttenuationModel::Inverse),
        "InverseSquared" => Some(AttenuationModel::InverseSquared),
        "Logarithmic" => Some(AttenuationModel::Logarithmic),
        "Custom" => Some(AttenuationModel::Custom { curve: Vec::new() }),
        _ => None,
    }
}

fn attenuation_model_field(component: &str, table: &Table) -> Result<AttenuationModel, NodeError> {
    let value = string_field(component, table, "AttenuationModel", "InverseSquared")?;
    attenuation_model_from_str(value).ok_or_else(|| {
        component_error(
            component,
            format!("field 'AttenuationModel' has invalid value '{value}'"),
        )
    })
}

fn optional_asset_id_field(
    component: &str,
    table: &Table,
    name: &str,
) -> Result<Option<AssetId>, NodeError> {
    let Some(value) = table.get(name) else {
        return Ok(None);
    };
    let Some(text) = value.as_str() else {
        return Err(component_error(
            component,
            format!("field '{name}' must be an asset id string"),
        ));
    };
    if text.is_empty() {
        return Ok(None);
    }
    text.parse::<AssetId>()
        .map(Some)
        .map_err(|err| component_error(component, format!("field '{name}' must be valid: {err}")))
}

fn string_field<'a>(
    component: &str,
    table: &'a Table,
    name: &str,
    default: &'a str,
) -> Result<&'a str, NodeError> {
    match table.get(name) {
        Some(value) => value
            .as_str()
            .ok_or_else(|| component_error(component, format!("field '{name}' must be a string"))),
        None => Ok(default),
    }
}

fn bool_field(
    component: &str,
    table: &Table,
    name: &str,
    default: bool,
) -> Result<bool, NodeError> {
    match table.get(name) {
        Some(Value::Boolean(value)) => Ok(*value),
        Some(_) => Err(component_error(
            component,
            format!("field '{name}' must be a boolean"),
        )),
        None => Ok(default),
    }
}

fn f32_field(component: &str, table: &Table, name: &str, default: f32) -> Result<f32, NodeError> {
    match table.get(name) {
        Some(value) => value
            .as_float()
            .map(|value| value as f32)
            .ok_or_else(|| component_error(component, format!("field '{name}' must be a float"))),
        None => Ok(default),
    }
}

fn u32_field(component: &str, table: &Table, name: &str, default: u32) -> Result<u32, NodeError> {
    let Some(value) = table.get(name) else {
        return Ok(default);
    };
    let Some(value) = value.as_integer() else {
        return Err(component_error(
            component,
            format!("field '{name}' must be an integer"),
        ));
    };
    if !(0..=u32::MAX as i64).contains(&value) {
        return Err(component_error(
            component,
            format!("field '{name}' must fit in u32"),
        ));
    }
    Ok(value as u32)
}

fn component_error(component: &str, message: impl Into<String>) -> NodeError {
    NodeError::ComponentDeserialize {
        component: component.to_string(),
        message: message.into(),
    }
}

#[cfg(all(test, feature = "dimension-2d", feature = "dimension-3d"))]
#[path = "tests/node_descriptors/mod.rs"]
mod tests;
