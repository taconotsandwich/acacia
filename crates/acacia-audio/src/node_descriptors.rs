use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_core::{AssetId, ComponentTypeId};
use acacia_loader::Handle;
use acacia_node::{NodeComponentDescriptor, NodeComponentRegistry, NodeError};

#[cfg(feature = "dimension-2d")]
use crate::components::{AudioListener2D, AudioSource2D};
#[cfg(feature = "dimension-3d")]
use crate::components::{AudioListener3D, AudioSource3D};
use crate::components::{AudioSourceComponent, AudioSourceSettings};
use crate::spatial::attenuation::AttenuationModel;
use crate::{AudioClip, BusId};

#[cfg(feature = "dimension-3d")]
pub fn register_audio_source3d_descriptor(registry: &mut NodeComponentRegistry) {
    register_audio_source_descriptor::<AudioSource3D>(registry);
}

#[cfg(feature = "dimension-2d")]
pub fn register_audio_source2d_descriptor(registry: &mut NodeComponentRegistry) {
    register_audio_source_descriptor::<AudioSource2D>(registry);
}

fn register_audio_source_descriptor<T>(registry: &mut NodeComponentRegistry)
where
    T: AudioSourceComponent,
{
    let component_name = T::COMPONENT_NAME;
    if registry.get_by_name(component_name).is_some() {
        return;
    }

    #[cfg(any(feature = "authoring", test))]
    let serialize_fn: acacia_node::SerializeFn = Arc::new(|world, entity| {
        let Some(component) = world.get_component::<T>(entity) else {
            return Ok(None);
        };
        let component = component.settings();
        let mut table = acacia_binary::Table::new();
        if let Some(sound_id) = component.sound_id {
            table.insert(
                "Sound".to_string(),
                acacia_binary::Value::String(sound_id.to_string()),
            );
        }
        table.insert(
            "Bus".to_string(),
            acacia_binary::Value::Integer(component.bus.0 as i64),
        );
        table.insert(
            "Volume".to_string(),
            acacia_binary::Value::Float(component.volume as f64),
        );
        table.insert(
            "Pitch".to_string(),
            acacia_binary::Value::Float(component.pitch as f64),
        );
        table.insert(
            "Pan".to_string(),
            acacia_binary::Value::Float(component.pan as f64),
        );
        table.insert(
            "MinDistance".to_string(),
            acacia_binary::Value::Float(component.min_distance as f64),
        );
        table.insert(
            "MaxDistance".to_string(),
            acacia_binary::Value::Float(component.max_distance as f64),
        );
        table.insert(
            "AttenuationModel".to_string(),
            acacia_binary::Value::String(
                attenuation_model_to_str(&component.attenuation_model).to_string(),
            ),
        );
        table.insert(
            "LoopEnabled".to_string(),
            acacia_binary::Value::Boolean(component.loop_enabled),
        );
        table.insert(
            "PlayOnStart".to_string(),
            acacia_binary::Value::Boolean(component.play_on_start),
        );
        Ok(Some(acacia_binary::Value::Table(table)))
    });

    let deserialize_fn: acacia_node::DeserializeFn = Arc::new(move |world, entity, value| {
        let table = value
            .as_table()
            .ok_or_else(|| component_error(component_name, "expected value table"))?;

        let sound_id = optional_asset_id_field(component_name, table, "Sound")?;
        let sound = sound_id.map(Handle::<AudioClip>::new);
        let settings = AudioSourceSettings {
            sound_id,
            sound,
            instances: Vec::new(),
            bus: BusId(u32_field(component_name, table, "Bus", 0)?),
            volume: f32_field(component_name, table, "Volume", 1.0)?,
            pitch: f32_field(component_name, table, "Pitch", 1.0)?,
            pan: f32_field(component_name, table, "Pan", 0.0)?,
            min_distance: f32_field(component_name, table, "MinDistance", 1.0)?,
            max_distance: f32_field(component_name, table, "MaxDistance", 100.0)?,
            attenuation_model: attenuation_model_field(component_name, table)?,
            loop_enabled: bool_field(component_name, table, "LoopEnabled", false)?,
            play_on_start: bool_field(component_name, table, "PlayOnStart", false)?,
            play_on_start_clip: None,
        };
        world.add_component(entity, T::from_settings(settings));
        Ok(())
    });

    #[cfg(any(feature = "authoring", test))]
    let default_fn: Option<acacia_node::DefaultFn> = Some(Arc::new(|| {
        let component = AudioSourceSettings::default();
        let mut table = acacia_binary::Table::new();
        table.insert(
            "Bus".to_string(),
            acacia_binary::Value::Integer(component.bus.0 as i64),
        );
        table.insert(
            "Volume".to_string(),
            acacia_binary::Value::Float(component.volume as f64),
        );
        table.insert(
            "Pitch".to_string(),
            acacia_binary::Value::Float(component.pitch as f64),
        );
        table.insert(
            "Pan".to_string(),
            acacia_binary::Value::Float(component.pan as f64),
        );
        table.insert(
            "MinDistance".to_string(),
            acacia_binary::Value::Float(component.min_distance as f64),
        );
        table.insert(
            "MaxDistance".to_string(),
            acacia_binary::Value::Float(component.max_distance as f64),
        );
        table.insert(
            "AttenuationModel".to_string(),
            acacia_binary::Value::String(
                attenuation_model_to_str(&component.attenuation_model).to_string(),
            ),
        );
        table.insert(
            "LoopEnabled".to_string(),
            acacia_binary::Value::Boolean(component.loop_enabled),
        );
        table.insert(
            "PlayOnStart".to_string(),
            acacia_binary::Value::Boolean(component.play_on_start),
        );
        Ok(acacia_binary::Value::Table(table))
    }));

    let descriptor = NodeComponentDescriptor::with_component_descriptor(
        component_name,
        audio_descriptor(
            component_name,
            T::DISPLAY_NAME,
            vec![
                field(
                    "Sound",
                    "Sound",
                    desc::FieldType::AssetRef { asset_type: None },
                ),
                field("Bus", "Bus", desc::FieldType::U32),
                field("Volume", "Volume", desc::FieldType::F32),
                field("Pitch", "Pitch", desc::FieldType::F32),
                field("Pan", "Pan", desc::FieldType::F32),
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
            ],
        ),
        ComponentTypeId::of::<T>(),
        deserialize_fn,
        Vec::new(),
    );
    #[cfg(any(feature = "authoring", test))]
    let descriptor = descriptor.with_authoring(serialize_fn, default_fn);
    registry.register_custom(descriptor);
}

#[cfg(feature = "dimension-3d")]
pub fn register_audio_listener3d_descriptor(registry: &mut NodeComponentRegistry) {
    register_audio_listener_descriptor::<AudioListener3D>(
        registry,
        "AudioListener3D",
        "Audio Listener 3D",
        |volume| AudioListener3D { volume },
        |listener| listener.volume,
    );
}

#[cfg(feature = "dimension-2d")]
pub fn register_audio_listener2d_descriptor(registry: &mut NodeComponentRegistry) {
    register_audio_listener_descriptor::<AudioListener2D>(
        registry,
        "AudioListener2D",
        "Audio Listener 2D",
        |volume| AudioListener2D { volume },
        |listener| listener.volume,
    );
}

fn register_audio_listener_descriptor<T>(
    registry: &mut NodeComponentRegistry,
    component_name: &'static str,
    display_name: &'static str,
    create: fn(f32) -> T,
    _volume: fn(&T) -> f32,
) where
    T: acacia_ecs::Component + Default + 'static,
{
    if registry.get_by_name(component_name).is_some() {
        return;
    }

    #[cfg(any(feature = "authoring", test))]
    let serialize_fn: acacia_node::SerializeFn = Arc::new(move |world, entity| {
        let Some(listener) = world.get_component::<T>(entity) else {
            return Ok(None);
        };
        let mut table = acacia_binary::Table::new();
        table.insert(
            "Volume".to_string(),
            acacia_binary::Value::Float(_volume(listener) as f64),
        );
        Ok(Some(acacia_binary::Value::Table(table)))
    });

    let deserialize_fn: acacia_node::DeserializeFn = Arc::new(move |world, entity, value| {
        let table = value
            .as_table()
            .ok_or_else(|| component_error(component_name, "expected value table"))?;
        world.add_component(
            entity,
            create(f32_field(component_name, table, "Volume", 1.0)?),
        );
        Ok(())
    });

    #[cfg(any(feature = "authoring", test))]
    let default_fn: Option<acacia_node::DefaultFn> = Some(Arc::new(|| {
        let mut table = acacia_binary::Table::new();
        table.insert("Volume".to_string(), acacia_binary::Value::Float(1.0));
        Ok(acacia_binary::Value::Table(table))
    }));

    let descriptor = NodeComponentDescriptor::with_component_descriptor(
        component_name,
        audio_descriptor(
            component_name,
            display_name,
            vec![field("Volume", "Volume", desc::FieldType::F32)],
        ),
        ComponentTypeId::of::<T>(),
        deserialize_fn,
        Vec::new(),
    );
    #[cfg(any(feature = "authoring", test))]
    let descriptor = descriptor.with_authoring(serialize_fn, default_fn);
    registry.register_custom(descriptor);
}

fn audio_descriptor(
    name: &'static str,
    display_name: &'static str,
    fields: Vec<desc::FieldDescriptor>,
) -> desc::ComponentDescriptor {
    // Spatial audio sources and listeners are positional, so they require a node
    // of their dimension. The `3D`/`2D` suffix in the component name is the
    // authoritative split (`AudioSource3D`/`AudioListener3D` vs the 2D pair).
    let dimension = if name.ends_with("2D") {
        desc::ComponentDimension::Requires2D
    } else {
        desc::ComponentDimension::Requires3D
    };
    #[cfg(feature = "authoring")]
    let display_name = dimensioned_component_display_name(name, display_name);
    let mut descriptor = desc::component_descriptor!(
        desc::DescriptorKey::new(format!("acacia.audio.{name}")).unwrap(),
        name,
        display_name,
        desc::ComponentCategory::Audio,
        desc::ComponentClassification::authoring(),
        dimension,
    );
    descriptor.fields = fields;
    descriptor
}

#[cfg(feature = "authoring")]
fn dimensioned_component_display_name(
    name: &'static str,
    display_name: &'static str,
) -> &'static str {
    if name.ends_with("2D") || name.ends_with("3D") {
        name
    } else {
        display_name
    }
}

fn field(
    name: &'static str,
    _display_name: &'static str,
    ty: desc::FieldType,
) -> desc::FieldDescriptor {
    desc::field_descriptor!(name, _display_name, ty)
}

#[cfg(any(feature = "authoring", test))]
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

fn attenuation_model_field(
    component: &'static str,
    table: &acacia_binary::Table,
) -> Result<AttenuationModel, NodeError> {
    let value = string_field(component, table, "AttenuationModel", "InverseSquared")?;
    attenuation_model_from_str(value).ok_or_else(|| {
        component_error(
            component,
            format!("field 'AttenuationModel' has invalid value '{value}'"),
        )
    })
}

fn optional_asset_id_field(
    component: &'static str,
    table: &acacia_binary::Table,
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
    component: &'static str,
    table: &'a acacia_binary::Table,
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
    component: &'static str,
    table: &acacia_binary::Table,
    name: &str,
    default: bool,
) -> Result<bool, NodeError> {
    match table.get(name) {
        Some(acacia_binary::Value::Boolean(value)) => Ok(*value),
        Some(_) => Err(component_error(
            component,
            format!("field '{name}' must be a boolean"),
        )),
        None => Ok(default),
    }
}

fn f32_field(
    component: &'static str,
    table: &acacia_binary::Table,
    name: &str,
    default: f32,
) -> Result<f32, NodeError> {
    match table.get(name) {
        Some(value) => value
            .as_float()
            .map(|value| value as f32)
            .ok_or_else(|| component_error(component, format!("field '{name}' must be a float"))),
        None => Ok(default),
    }
}

fn u32_field(
    component: &'static str,
    table: &acacia_binary::Table,
    name: &str,
    default: u32,
) -> Result<u32, NodeError> {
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

fn component_error(component: &'static str, message: impl Into<String>) -> NodeError {
    NodeError::ComponentDeserialize {
        component: component.to_string(),
        message: message.into(),
    }
}
