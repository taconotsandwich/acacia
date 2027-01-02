use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use acacia_core::{
    Asset, AssetId, SettingBlend, SettingEnumValue, SettingField, SettingRange, SettingSchema, SettingValue,
    SettingValueKind, Vector2, Vector3, Vector4,
};
use acacia_scripting_core::zone_schema_records::{MANAGED_ZONE_MANIFEST_SCHEMA, ZoneSchemaDeclaration};
#[cfg(any(feature = "acacia-rendering3d", feature = "acacia-audio"))]
use acacia_zone::ZoneOverride;
use acacia_zone::{ZoneOverrideRegistry, ZoneProfile, ZoneResolveMode};
use serde::Deserialize;

use super::BuildContext;
use crate::error::{BuildError, ZoneBuildError};

const MANAGED_OWNER: &str = "managed:gameplay";
const MANAGED_MANIFEST_FILE: &str = "zone_schema_manifest.json";
const ENGINE_OWNERS: &[&str] = &[
    "acacia-post",
    "acacia-material",
    "acacia-render3d",
    "acacia-environment",
    "acacia-audio-spatial",
];

pub(super) struct PackedZoneProfile {
    pub(super) path: String,
    pub(super) profile: ZoneProfile,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ManagedManifest {
    schema_version: u32,
    schemas: Vec<ManagedSchema>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ManagedSchema {
    type_name: String,
    resolve_mode: ZoneResolveMode,
    fields: Vec<ManagedField>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ManagedField {
    name: String,
    value_kind: SettingValueKind,
    blend: SettingBlend,
    label: String,
    units: String,
    range: Option<SettingRange>,
    enum_values: Vec<SettingEnumValue>,
    asset_type: Option<String>,
    name_scope: Option<String>,
}

pub(super) fn build_zone_registry(ctx: &BuildContext) -> Result<ZoneOverrideRegistry, BuildError> {
    let registry = acacia_zone::engine::runtime_zone_registry();
    register_engine_schemas(&registry, ctx)?;
    register_native_schemas(&registry, ctx)?;
    register_managed_schemas(&registry, ctx)?;
    Ok(registry)
}

pub(super) fn validate_zone_profile_payload(
    registry: &ZoneOverrideRegistry,
    path: &str,
    type_name: &str,
    bytes: &[u8],
) -> Result<Option<PackedZoneProfile>, BuildError> {
    if type_name != ZoneProfile::TYPE_NAME {
        return Ok(None);
    }
    let profile = acacia_zone::engine::decode_zone_profile(bytes, registry)
        .and_then(|profile| profile.validate().map(|()| profile))
        .map_err(|source| ZoneBuildError::DecodeProfile {
            path: path.to_owned(),
            source,
        })?;
    Ok(Some(PackedZoneProfile {
        path: path.to_owned(),
        profile,
    }))
}

fn project_audio_bus_names(ctx: &BuildContext) -> Result<HashSet<String>, BuildError> {
    let config_path = ctx
        .project_dir
        .join(acacia_project::scaffold::PROJECT_AUDIO_MIXER_CONFIG);
    if !config_path.is_file() {
        return Ok(HashSet::from(["Master".to_owned()]));
    }
    let buses = acacia_bindgen::audio_bus_gen::load_audio_bus_config(&config_path)?;
    Ok(buses.into_iter().map(|entry| entry.name).collect())
}

pub(super) fn validate_zone_profile_dependencies(
    ctx: &BuildContext,
    registry: &ZoneOverrideRegistry,
    profiles: &[PackedZoneProfile],
    packed_asset_types: &HashMap<AssetId, String>,
) -> Result<(), BuildError> {
    if profiles.is_empty() {
        return Ok(());
    }
    let schemas = acacia_zone::engine::zone_schemas(registry);
    let mut audio_bus_names: Option<HashSet<String>> = None;
    for entry in profiles {
        for (schema, _) in &schemas {
            let asset_fields: Vec<_> = schema
                .fields
                .iter()
                .filter(|field| field.value_kind == SettingValueKind::AssetReference)
                .collect();
            let bus_fields: Vec<_> = schema
                .fields
                .iter()
                .filter(|field| {
                    field.value_kind == SettingValueKind::NameReference
                        && field.name_scope.as_deref() == Some("audio.bus")
                })
                .collect();
            if asset_fields.is_empty() && bus_fields.is_empty() {
                continue;
            }
            let binding = acacia_zone::engine::bind_zone_type(registry, &schema.type_name).map_err(|source| {
                ZoneBuildError::BindSchema {
                    type_name: schema.type_name.clone(),
                    source,
                }
            })?;
            let Some(block) = entry
                .profile
                .get(&binding)
                .map_err(|source| ZoneBuildError::ReadProfileField {
                    path: entry.path.clone(),
                    source,
                })?
            else {
                continue;
            };
            for field in asset_fields {
                let value = block
                    .get(&field.name)
                    .map_err(|source| ZoneBuildError::ReadProfileField {
                        path: entry.path.clone(),
                        source: source.into(),
                    })?;
                let SettingValue::AssetReference(target_id) = value.value else {
                    continue;
                };
                if target_id == AssetId::NIL {
                    continue;
                }
                let expected = field.asset_type.as_deref().unwrap_or("");
                let Some(actual) = packed_asset_types.get(&target_id) else {
                    return Err(ZoneBuildError::UnpackedAssetReference {
                        path: entry.path.clone(),
                        type_name: schema.type_name.clone(),
                        field: field.name.clone(),
                        asset_id: target_id,
                    }
                    .into());
                };
                if actual != expected {
                    return Err(ZoneBuildError::AssetTypeMismatch {
                        path: entry.path.clone(),
                        type_name: schema.type_name.clone(),
                        field: field.name.clone(),
                        expected: expected.to_owned(),
                        asset_id: target_id,
                        actual: actual.clone(),
                    }
                    .into());
                }
            }
            for field in bus_fields {
                let value = block
                    .get(&field.name)
                    .map_err(|source| ZoneBuildError::ReadProfileField {
                        path: entry.path.clone(),
                        source: source.into(),
                    })?;
                let SettingValue::NameReference(bus_name) = value.value else {
                    continue;
                };
                let trimmed = bus_name.trim();
                if trimmed.is_empty() {
                    return Err(ZoneBuildError::EmptyAudioBusName {
                        path: entry.path.clone(),
                        type_name: schema.type_name.clone(),
                        field: field.name.clone(),
                    }
                    .into());
                }
                let valid_buses = match &audio_bus_names {
                    Some(names) => names,
                    None => {
                        audio_bus_names = Some(project_audio_bus_names(ctx)?);
                        audio_bus_names.as_ref().expect("populated audio bus names")
                    }
                };
                if !valid_buses.contains(trimmed) {
                    return Err(ZoneBuildError::UnknownAudioBus {
                        path: entry.path.clone(),
                        type_name: schema.type_name.clone(),
                        field: field.name.clone(),
                        bus: trimmed.to_owned(),
                    }
                    .into());
                }
            }
        }
    }
    Ok(())
}

fn zone_err(context: &str, source: acacia_zone::ZoneError) -> BuildError {
    ZoneBuildError::RegisterSchema {
        context: context.to_owned(),
        source,
    }
    .into()
}

fn register_engine_schemas(registry: &ZoneOverrideRegistry, ctx: &BuildContext) -> Result<(), BuildError> {
    #[cfg(feature = "acacia-post")]
    if ctx.runtime_includes("acacia-post") {
        let batch = acacia_zone::engine::begin_zone_registration(registry, "acacia-post")
            .map_err(|e| zone_err("register acacia-post zone schemas", e))?;
        batch
            .register::<acacia_post::BloomOverride>()
            .map_err(|e| zone_err("register acacia-post bloom schema", e))?;
        batch
            .register::<acacia_post::ColorGradingOverride>()
            .map_err(|e| zone_err("register acacia-post color grading schema", e))?;
        batch
            .register::<acacia_post::TonemapOverride>()
            .map_err(|e| zone_err("register acacia-post tonemap schema", e))?;
        #[cfg(feature = "acacia-rendering3d")]
        if ctx.runtime_includes("acacia-rendering3d") {
            batch
                .register::<acacia_post::DepthOfFieldOverride>()
                .map_err(|e| zone_err("register acacia-post depth of field schema", e))?;
            batch
                .register::<acacia_post::MotionBlurOverride>()
                .map_err(|e| zone_err("register acacia-post motion blur schema", e))?;
        }
        batch
            .commit()
            .map_err(|e| zone_err("commit acacia-post zone schemas", e))?;
    }

    #[cfg(feature = "acacia-rendering3d")]
    if ctx.runtime_includes("acacia-rendering3d") {
        register_pair::<acacia_material::ContactShadowOverride>(registry, "acacia-material")?;
        register_pair::<acacia_render3d::ExposureOverride>(registry, "acacia-render3d")?;
    }

    #[cfg(feature = "acacia-environment3d")]
    if ctx.runtime_includes("acacia-environment3d") {
        let batch = acacia_zone::engine::begin_zone_registration(registry, "acacia-environment")
            .map_err(|e| zone_err("register acacia-environment zone schemas", e))?;
        batch
            .register::<acacia_environment::AtmosphereOverride>()
            .map_err(|e| zone_err("register atmosphere zone schema", e))?;
        batch
            .register::<acacia_environment::VolumetricCloudsOverride>()
            .map_err(|e| zone_err("register volumetric clouds zone schema", e))?;
        batch
            .commit()
            .map_err(|e| zone_err("commit acacia-environment zone schemas", e))?;
    }

    #[cfg(feature = "acacia-audio")]
    if ctx.runtime_includes("acacia-audio") {
        register_pair::<acacia_audio::AudioReverbSend>(registry, "acacia-audio-spatial")?;
    }

    #[cfg(not(any(
        feature = "acacia-post",
        feature = "acacia-rendering3d",
        feature = "acacia-environment3d",
        feature = "acacia-audio"
    )))]
    let _ = (registry, ctx);

    Ok(())
}

#[cfg(any(feature = "acacia-rendering3d", feature = "acacia-audio"))]
fn register_pair<T: ZoneOverride>(registry: &ZoneOverrideRegistry, owner: &str) -> Result<(), BuildError> {
    let batch = acacia_zone::engine::begin_zone_registration(registry, owner)
        .map_err(|e| zone_err("register engine zone schema", e))?;
    batch
        .register::<T>()
        .map_err(|e| zone_err("register engine zone schema", e))?;
    batch.commit().map_err(|e| zone_err("commit engine zone schema", e))
}

fn register_native_schemas(registry: &ZoneOverrideRegistry, ctx: &BuildContext) -> Result<(), BuildError> {
    let records: Vec<ZoneSchemaDeclaration> = ctx
        .native_zone_schemas
        .iter()
        .filter(|entry| !ENGINE_OWNERS.contains(&entry.owner.as_str()))
        .map(|entry| ZoneSchemaDeclaration {
            owner: entry.owner.clone(),
            schema: entry.schema.clone(),
        })
        .collect();
    if records.is_empty() {
        return Ok(());
    }
    acacia_zone::engine::register_zone_schema_records(registry, "native:rust", &records)
        .map_err(|e| zone_err("register native project zone schemas", e))
}

fn register_managed_schemas(registry: &ZoneOverrideRegistry, ctx: &BuildContext) -> Result<(), BuildError> {
    let path = match &ctx.managed_zone_schema_manifest {
        Some(path) => path.clone(),
        None => {
            let candidate = default_manifest_path(ctx);
            if !candidate.is_file() {
                return Ok(());
            }
            candidate
        }
    };
    let text = std::fs::read_to_string(&path).map_err(|source| ZoneBuildError::ReadManagedSchemaManifest {
        path: path.clone(),
        source,
    })?;
    let manifest: ManagedManifest =
        serde_json::from_str(&text).map_err(|source| ZoneBuildError::ParseManagedSchemaManifest {
            path: path.clone(),
            source,
        })?;
    if manifest.schema_version != MANAGED_ZONE_MANIFEST_SCHEMA {
        return Err(ZoneBuildError::UnsupportedManagedSchemaVersion {
            path: path.clone(),
            actual: manifest.schema_version,
            expected: MANAGED_ZONE_MANIFEST_SCHEMA,
        }
        .into());
    }
    if manifest.schemas.is_empty() {
        return Ok(());
    }
    let batch = acacia_zone::engine::begin_zone_registration(registry, MANAGED_OWNER)
        .map_err(|e| zone_err("register managed zone schemas", e))?;
    for entry in manifest.schemas {
        let resolve_mode = entry.resolve_mode;
        let schema = build_managed_schema(&path, entry)?;
        batch
            .register_schema(schema, resolve_mode)
            .map_err(|e| zone_err("stage managed zone schema", e))?;
    }
    batch.commit().map_err(|e| zone_err("commit managed zone schemas", e))
}

fn default_manifest_path(ctx: &BuildContext) -> PathBuf {
    ctx.paths.scripts_dir().join(MANAGED_MANIFEST_FILE)
}

fn build_managed_schema(path: &Path, entry: ManagedSchema) -> Result<SettingSchema, BuildError> {
    let mut fields = Vec::with_capacity(entry.fields.len());
    for field in entry.fields {
        let default_value = synthetic_default(field.value_kind, field.range, &field.enum_values);
        let mut built = SettingField::new(field.name, default_value)
            .with_blend(field.blend)
            .with_label(field.label)
            .with_units(field.units)
            .with_enum_values(field.enum_values);
        built.range = field.range;
        built.asset_type = field.asset_type;
        built.name_scope = field.name_scope;
        built
            .validate()
            .map_err(|source| ZoneBuildError::InvalidManagedSchema {
                type_name: entry.type_name.clone(),
                path: path.to_path_buf(),
                source: source.into(),
            })?;
        fields.push(built);
    }
    SettingSchema::new(entry.type_name.clone(), fields).map_err(|source| {
        ZoneBuildError::InvalidManagedSchema {
            type_name: entry.type_name,
            path: path.to_path_buf(),
            source: source.into(),
        }
        .into()
    })
}

fn synthetic_default(
    kind: SettingValueKind,
    range: Option<SettingRange>,
    enum_values: &[SettingEnumValue],
) -> SettingValue {
    let bounded = |fallback: f64| -> f64 {
        let low = range.and_then(|r| r.min).unwrap_or(fallback);
        let high = range.and_then(|r| r.max).unwrap_or(fallback);
        fallback.max(low).min(high)
    };
    match kind {
        SettingValueKind::Bool => SettingValue::Bool(false),
        SettingValueKind::Int => SettingValue::Int(bounded(0.0).round() as i32),
        SettingValueKind::UInt => SettingValue::UInt(bounded(0.0).max(0.0).round() as u32),
        SettingValueKind::Float => SettingValue::Float(bounded(0.0) as f32),
        SettingValueKind::Vector2 => SettingValue::Vector2(Vector2::splat(bounded(0.0) as f32)),
        SettingValueKind::Vector3 => SettingValue::Vector3(Vector3::splat(bounded(0.0) as f32)),
        SettingValueKind::Vector4 => SettingValue::Vector4(Vector4::splat(bounded(0.0) as f32)),
        SettingValueKind::Color => {
            let c = bounded(0.0).clamp(0.0, 1.0) as f32;
            SettingValue::Color(acacia_core::engine::color(c, c, c, c))
        }
        SettingValueKind::Enum => SettingValue::Enum(enum_values.first().map(|v| v.value).unwrap_or(0)),
        SettingValueKind::AssetReference => SettingValue::AssetReference(AssetId::NIL),
        SettingValueKind::NameReference => SettingValue::NameReference(String::new()),
    }
}
