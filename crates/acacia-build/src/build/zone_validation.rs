use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use acacia_core::{Asset, AssetId, Color};
use acacia_scripting_core::zone_schema_records::{MANAGED_ZONE_MANIFEST_SCHEMA, ZoneSchemaDeclaration};
#[cfg(any(feature = "acacia-rendering3d", feature = "acacia-audio"))]
use acacia_zone::ZoneOverride;
use acacia_zone::{
    ZoneBlend, ZoneEnumValue, ZoneFieldSchema, ZoneFieldValue, ZoneOverrideRegistry, ZoneProfile, ZoneRange,
    ZoneResolveMode, ZoneSchema, ZoneValueKind,
};
use glam::{Vec2, Vec3, Vec4};
use serde::Deserialize;

use super::BuildContext;
use crate::error::BuildError as CliError;
use crate::platform::TargetPlatform;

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
    value_kind: ZoneValueKind,
    blend: ZoneBlend,
    label: String,
    units: String,
    range: Option<ZoneRange>,
    enum_values: Vec<ZoneEnumValue>,
    asset_type: Option<String>,
    name_scope: Option<String>,
}

pub(super) fn build_zone_registry(ctx: &BuildContext) -> Result<ZoneOverrideRegistry, CliError> {
    let registry = ZoneOverrideRegistry::new_runtime();
    if !ctx.is_server() {
        register_engine_schemas(&registry, ctx)?;
    }
    register_native_schemas(&registry, ctx)?;
    register_managed_schemas(&registry, ctx)?;
    Ok(registry)
}

pub(super) fn validate_zone_profile_payload(
    registry: &ZoneOverrideRegistry,
    path: &str,
    type_name: &str,
    bytes: &[u8],
) -> Result<Option<PackedZoneProfile>, CliError> {
    if type_name != ZoneProfile::TYPE_NAME {
        return Ok(None);
    }
    let profile = ZoneProfile::decode(bytes, registry).map_err(|err| {
        CliError::Other(format!(
            "zone profile '{path}' is invalid for this build's enabled zone schemas: {err}"
        ))
    })?;
    Ok(Some(PackedZoneProfile {
        path: path.to_owned(),
        profile,
    }))
}

fn project_audio_bus_names(ctx: &BuildContext) -> Result<HashSet<String>, CliError> {
    let config_path = ctx
        .project_dir
        .join(acacia_project::scaffold::PROJECT_AUDIO_MIXER_CONFIG);
    if !config_path.is_file() {
        return Ok(HashSet::from(["Master".to_owned()]));
    }
    let buses = acacia_bindgen::audio_bus_gen::load_audio_bus_config(&config_path)
        .map_err(|err| CliError::Other(err.to_string()))?;
    Ok(buses.into_iter().map(|entry| entry.name).collect())
}

pub(super) fn validate_zone_profile_dependencies(
    ctx: &BuildContext,
    registry: &ZoneOverrideRegistry,
    profiles: &[PackedZoneProfile],
    packed_asset_types: &HashMap<AssetId, String>,
) -> Result<(), CliError> {
    if profiles.is_empty() {
        return Ok(());
    }
    let schemas = registry.schemas();
    let mut audio_bus_names: Option<HashSet<String>> = None;
    for entry in profiles {
        for schema in &schemas {
            let asset_fields: Vec<_> = schema
                .fields
                .iter()
                .filter(|field| field.value_kind == ZoneValueKind::AssetReference)
                .collect();
            let bus_fields: Vec<_> = schema
                .fields
                .iter()
                .filter(|field| {
                    field.value_kind == ZoneValueKind::NameReference && field.name_scope.as_deref() == Some("audio.bus")
                })
                .collect();
            if asset_fields.is_empty() && bus_fields.is_empty() {
                continue;
            }
            let binding = registry
                .bind(&schema.type_name)
                .map_err(|err| CliError::Other(format!("zone schema '{}': {err}", schema.type_name)))?;
            let Some(block) = entry
                .profile
                .get(&binding)
                .map_err(|err| CliError::Other(format!("zone profile '{}': {err}", entry.path)))?
            else {
                continue;
            };
            for field in asset_fields {
                let value = block
                    .get(&field.name)
                    .map_err(|err| CliError::Other(format!("zone profile '{}': {err}", entry.path)))?;
                let ZoneFieldValue::AssetReference(target_id) = value.value else {
                    continue;
                };
                if target_id == AssetId::NIL {
                    continue;
                }
                let expected = field.asset_type.as_deref().unwrap_or("");
                let Some(actual) = packed_asset_types.get(&target_id) else {
                    return Err(CliError::Other(format!(
                        "zone profile '{}' field '{}.{}' references asset {target_id}, which was not packed into any \
                         content group or is editor-only",
                        entry.path, schema.type_name, field.name
                    )));
                };
                if actual != expected {
                    return Err(CliError::Other(format!(
                        "zone profile '{}' field '{}.{}' requires asset type '{expected}', but asset {target_id} \
                         has type '{actual}'",
                        entry.path, schema.type_name, field.name
                    )));
                }
            }
            for field in bus_fields {
                let value = block
                    .get(&field.name)
                    .map_err(|err| CliError::Other(format!("zone profile '{}': {err}", entry.path)))?;
                let ZoneFieldValue::NameReference(bus_name) = value.value else {
                    continue;
                };
                let trimmed = bus_name.trim();
                if trimmed.is_empty() {
                    return Err(CliError::Other(format!(
                        "zone profile '{}' field '{}.{}' requires a non-empty audio bus name",
                        entry.path, schema.type_name, field.name
                    )));
                }
                let valid_buses = match &audio_bus_names {
                    Some(names) => names,
                    None => {
                        audio_bus_names = Some(project_audio_bus_names(ctx)?);
                        audio_bus_names.as_ref().expect("populated audio bus names")
                    }
                };
                if !valid_buses.contains(trimmed) {
                    return Err(CliError::Other(format!(
                        "zone profile '{}' field '{}.{}' references unknown audio bus '{trimmed}'",
                        entry.path, schema.type_name, field.name
                    )));
                }
            }
        }
    }
    Ok(())
}

fn zone_err(context: &str, err: acacia_zone::ZoneError) -> CliError {
    CliError::Other(format!("{context}: {err}"))
}

fn register_engine_schemas(registry: &ZoneOverrideRegistry, ctx: &BuildContext) -> Result<(), CliError> {
    #[cfg(feature = "acacia-post")]
    if ctx.engine_packages.contains("acacia-post") {
        let batch = registry
            .begin_registration("acacia-post")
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
        if ctx.engine_packages.contains("acacia-rendering3d") {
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
    if ctx.engine_packages.contains("acacia-rendering3d") {
        register_pair::<acacia_material::ContactShadowOverride>(registry, "acacia-material")?;
        register_pair::<acacia_render3d::ExposureOverride>(registry, "acacia-render3d")?;
    }

    #[cfg(feature = "acacia-environment3d")]
    if ctx.engine_packages.contains("acacia-environment3d") {
        let batch = registry
            .begin_registration("acacia-environment")
            .map_err(|e| zone_err("register acacia-environment zone schemas", e))?;
        batch
            .register::<acacia_environment::AtmosphereOverride>()
            .map_err(|e| zone_err("register atmosphere zone schema", e))?;
        batch
            .register::<acacia_environment::CloudCoverageOverride>()
            .map_err(|e| zone_err("register cloud coverage zone schema", e))?;
        batch
            .commit()
            .map_err(|e| zone_err("commit acacia-environment zone schemas", e))?;
    }

    #[cfg(feature = "acacia-audio")]
    if ctx.engine_packages.contains("acacia-audio") {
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
fn register_pair<T: ZoneOverride>(registry: &ZoneOverrideRegistry, owner: &str) -> Result<(), CliError> {
    let batch = registry
        .begin_registration(owner)
        .map_err(|e| zone_err("register engine zone schema", e))?;
    batch
        .register::<T>()
        .map_err(|e| zone_err("register engine zone schema", e))?;
    batch.commit().map_err(|e| zone_err("commit engine zone schema", e))
}

fn register_native_schemas(registry: &ZoneOverrideRegistry, ctx: &BuildContext) -> Result<(), CliError> {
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
    registry
        .register_schema_records("native:rust", &records)
        .map_err(|e| zone_err("register native project zone schemas", e))
}

fn register_managed_schemas(registry: &ZoneOverrideRegistry, ctx: &BuildContext) -> Result<(), CliError> {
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
    let text = std::fs::read_to_string(&path).map_err(|error| {
        CliError::Other(format!(
            "failed to read managed zone schema manifest {}: {error}",
            path.display()
        ))
    })?;
    let manifest: ManagedManifest = serde_json::from_str(&text).map_err(|error| {
        CliError::Other(format!(
            "invalid managed zone schema manifest {}: {error}",
            path.display()
        ))
    })?;
    if manifest.schema_version != MANAGED_ZONE_MANIFEST_SCHEMA {
        return Err(CliError::Other(format!(
            "managed zone schema manifest {} has unsupported schemaVersion {}; expected {MANAGED_ZONE_MANIFEST_SCHEMA}",
            path.display(),
            manifest.schema_version
        )));
    }
    if manifest.schemas.is_empty() {
        return Ok(());
    }
    let batch = registry
        .begin_registration(MANAGED_OWNER)
        .map_err(|e| zone_err("register managed zone schemas", e))?;
    for entry in manifest.schemas {
        let schema = build_managed_schema(&path, entry)?;
        batch
            .register_schema(schema)
            .map_err(|e| zone_err("stage managed zone schema", e))?;
    }
    batch.commit().map_err(|e| zone_err("commit managed zone schemas", e))
}

fn default_manifest_path(ctx: &BuildContext) -> PathBuf {
    let subdir = if ctx.target == TargetPlatform::Web {
        "scripts-web"
    } else {
        acacia_paths::SCRIPTS_NATIVE_SUBDIR
    };
    ctx.build_dir.join(subdir).join(MANAGED_MANIFEST_FILE)
}

fn build_managed_schema(path: &Path, entry: ManagedSchema) -> Result<ZoneSchema, CliError> {
    let mut fields = Vec::with_capacity(entry.fields.len());
    for field in entry.fields {
        let default_value = synthetic_default(field.value_kind, field.range, &field.enum_values);
        let built = ZoneFieldSchema::new(
            field.name,
            field.value_kind,
            default_value,
            field.blend,
            field.label,
            field.units,
            field.range,
            field.enum_values,
            field.asset_type,
            field.name_scope,
        )
        .map_err(|err| {
            CliError::Other(format!(
                "invalid managed zone schema '{}' in {}: {err}",
                entry.type_name,
                path.display()
            ))
        })?;
        fields.push(built);
    }
    ZoneSchema::new(entry.type_name.clone(), entry.resolve_mode, fields).map_err(|err| {
        CliError::Other(format!(
            "invalid managed zone schema '{}' in {}: {err}",
            entry.type_name,
            path.display()
        ))
    })
}

fn synthetic_default(kind: ZoneValueKind, range: Option<ZoneRange>, enum_values: &[ZoneEnumValue]) -> ZoneFieldValue {
    let bounded = |fallback: f64| -> f64 {
        let low = range.and_then(|r| r.min).unwrap_or(fallback);
        let high = range.and_then(|r| r.max).unwrap_or(fallback);
        fallback.max(low).min(high)
    };
    match kind {
        ZoneValueKind::Bool => ZoneFieldValue::Bool(false),
        ZoneValueKind::I32 => ZoneFieldValue::I32(bounded(0.0).round() as i32),
        ZoneValueKind::U32 => ZoneFieldValue::U32(bounded(0.0).max(0.0).round() as u32),
        ZoneValueKind::F32 => ZoneFieldValue::F32(bounded(0.0) as f32),
        ZoneValueKind::Vec2 => ZoneFieldValue::Vec2(Vec2::splat(bounded(0.0) as f32)),
        ZoneValueKind::Vec3 => ZoneFieldValue::Vec3(Vec3::splat(bounded(0.0) as f32)),
        ZoneValueKind::Vec4 => ZoneFieldValue::Vec4(Vec4::splat(bounded(0.0) as f32)),
        ZoneValueKind::Color => {
            let c = bounded(0.0).clamp(0.0, 1.0) as f32;
            ZoneFieldValue::Color(Color::new(c, c, c, c))
        }
        ZoneValueKind::Enum => ZoneFieldValue::Enum(enum_values.first().map(|v| v.value).unwrap_or(0)),
        ZoneValueKind::AssetReference => ZoneFieldValue::AssetReference(AssetId::NIL),
        ZoneValueKind::NameReference => ZoneFieldValue::NameReference(String::new()),
    }
}
