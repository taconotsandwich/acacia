//! Dynamic discovery of built-in, native project, and managed zone override schemas.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use acacia_core::{
    AssetId, SettingBlend, SettingEnumValue, SettingField, SettingRange, SettingSchema, SettingValue, SettingValueKind,
    Vector2, Vector3, Vector4,
};
use acacia_engine_packages::package_spec;
use acacia_project::manifest::{ManifestError, ProjectManifest};
use acacia_project::native_plugins::play_image::ProjectPlayImage;
use acacia_script_manifest::ScriptManifestJson;
use acacia_scripting_core::zone_schema_records::{
    MANAGED_ZONE_MANIFEST_SCHEMA, ZoneSchemaDeclaration, collect_zone_schemas,
};
use acacia_zone::__private::SchemaBody;
use acacia_zone::{ZoneOverrideRegistry, ZoneResolveMode};
use serde::Deserialize;

const MANAGED_MANIFEST_FILE: &str = "zone_schema_manifest.json";
const BUILTIN_OWNER_PREFIX: &str = "acacia-";

/// Where a discovered [`SettingSchema`] originated.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ZoneSchemaOrigin {
    Builtin,
    NativeProject,
    ManagedProject,
}

/// One validated schema entry tracked by [`ZoneSchemaCatalog`].
#[derive(Clone, Debug, PartialEq)]
pub struct DiscoveredZoneSchema {
    pub owner: String,
    pub origin: ZoneSchemaOrigin,
    pub schema: SettingSchema,
    pub resolve_mode: ZoneResolveMode,
}

/// Collection of zone override schemas available to a project's profile editor.
pub struct ZoneSchemaCatalog {
    pub registry: ZoneOverrideRegistry,
    pub entries: BTreeMap<String, DiscoveredZoneSchema>,
    pub diagnostics: Vec<String>,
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

impl ZoneSchemaCatalog {
    /// Discovers linked engine schemas filtered by `project_dir`'s enabled packages,
    /// built native plugin schemas, and emitted managed `zone_schema_manifest.json` schemas.
    pub fn discover(project_dir: Option<&Path>) -> Self {
        let mut diagnostics = Vec::new();
        let enabled_crates = project_dir.and_then(|dir| match enabled_package_crates(dir) {
            Ok(crates) => crates,
            Err(error) => {
                diagnostics.push(error);
                None
            }
        });

        let builtin = match collect_zone_schemas() {
            Ok(records) => records,
            Err(error) => {
                diagnostics.push(format!("failed to collect linked engine zone schemas: {error}"));
                Vec::new()
            }
        };

        let native = project_dir
            .map(|dir| load_native_project_schemas(dir, &mut diagnostics))
            .unwrap_or_default();

        let managed_texts = project_dir
            .map(|dir| load_managed_manifest_texts(dir, &mut diagnostics))
            .unwrap_or_default();

        let mut catalog = Self::from_sources(&builtin, &native, &managed_texts, enabled_crates.as_ref());
        catalog.diagnostics.splice(0..0, diagnostics);
        catalog
    }

    /// Builds a schema catalog purely from explicit declaration slices and managed manifest JSON strings.
    pub fn from_sources(
        builtin: &[ZoneSchemaDeclaration],
        native: &[ZoneSchemaDeclaration],
        managed_json_docs: &[(String, String)],
        enabled_crates: Option<&HashSet<String>>,
    ) -> Self {
        let registry = acacia_zone::engine::authoring_zone_registry();
        let mut entries = BTreeMap::new();
        let mut diagnostics = Vec::new();

        for decl in builtin {
            if let Some(allowed) = enabled_crates
                && !allowed.contains(&decl.owner)
            {
                continue;
            }
            register_declaration(
                &registry,
                &mut entries,
                &mut diagnostics,
                decl,
                ZoneSchemaOrigin::Builtin,
            );
        }

        for decl in native {
            if decl.owner.starts_with(BUILTIN_OWNER_PREFIX)
                && enabled_crates.is_some_and(|allowed| !allowed.contains(&decl.owner))
            {
                continue;
            }
            if builtin.iter().any(|b| b.owner == decl.owner && b.schema == decl.schema) {
                continue;
            }
            register_declaration(
                &registry,
                &mut entries,
                &mut diagnostics,
                decl,
                ZoneSchemaOrigin::NativeProject,
            );
        }

        for (source_label, json_text) in managed_json_docs {
            match parse_managed_schemas(source_label, json_text) {
                Ok(schemas) => {
                    for (schema, resolve_mode) in schemas {
                        if entries.contains_key(&schema.type_name) {
                            continue;
                        }
                        let owner = "managed:gameplay".to_string();
                        if register_one_schema(&registry, &owner, &schema, resolve_mode, &mut diagnostics) {
                            entries.insert(
                                schema.type_name.clone(),
                                DiscoveredZoneSchema {
                                    owner,
                                    origin: ZoneSchemaOrigin::ManagedProject,
                                    schema,
                                    resolve_mode,
                                },
                            );
                        }
                    }
                }
                Err(error) => diagnostics.push(error),
            }
        }

        Self {
            registry,
            entries,
            diagnostics,
        }
    }

    /// Returns a discovered schema by `type_name`.
    pub fn get(&self, type_name: &str) -> Option<&DiscoveredZoneSchema> {
        self.entries.get(type_name)
    }

    /// Lists all discovered schema type names in sorted order.
    pub fn type_names(&self) -> Vec<&str> {
        self.entries.keys().map(String::as_str).collect()
    }
}

fn enabled_package_crates(project_dir: &Path) -> Result<Option<HashSet<String>>, String> {
    let manifest = match ProjectManifest::load(project_dir) {
        Ok(manifest) => manifest,
        Err(ManifestError::NotFound(_)) => return Ok(None),
        Err(error) => return Err(format!("failed to load project manifest for zone schemas: {error}")),
    };
    let resolved = manifest
        .resolve_engine_packages()
        .map_err(|error| format!("failed to resolve engine packages for zone schemas: {error}"))?;
    let mut crates = HashSet::new();
    for package_id in resolved.enabled() {
        if let Some(spec) = package_spec(package_id) {
            for krate in spec.crates {
                crates.insert((*krate).to_string());
            }
        }
    }
    Ok(Some(crates))
}

fn load_native_project_schemas(project_dir: &Path, diagnostics: &mut Vec<String>) -> Vec<ZoneSchemaDeclaration> {
    let image = match ProjectPlayImage::load(project_dir) {
        Ok(image) => image,
        Err(_) => return Vec::new(),
    };
    let text = match std::fs::read_to_string(&image.manifest) {
        Ok(text) => text,
        Err(error) => {
            diagnostics.push(format!(
                "failed to read native script zone schema manifest {}: {error}",
                image.manifest.display()
            ));
            return Vec::new();
        }
    };
    let document: ScriptManifestJson = match serde_json::from_str(&text) {
        Ok(doc) => doc,
        Err(error) => {
            diagnostics.push(format!(
                "invalid native script zone schema manifest {}: {error}",
                image.manifest.display()
            ));
            return Vec::new();
        }
    };
    document
        .zone_schemas
        .into_iter()
        .map(|entry| ZoneSchemaDeclaration {
            owner: entry.owner,
            schema: entry.schema,
        })
        .collect()
}

fn load_managed_manifest_texts(project_dir: &Path, diagnostics: &mut Vec<String>) -> Vec<(String, String)> {
    let candidates = [
        acacia_paths::editor_scripts_native_dir(project_dir).join(MANAGED_MANIFEST_FILE),
        project_dir.join("build/scripts-native").join(MANAGED_MANIFEST_FILE),
        project_dir.join("build/scripts-web").join(MANAGED_MANIFEST_FILE),
    ];
    let mut loaded = Vec::new();
    for candidate in candidates {
        if !candidate.is_file() {
            continue;
        }
        match std::fs::read_to_string(&candidate) {
            Ok(text) => {
                loaded.push((candidate.display().to_string(), text));
                break;
            }
            Err(error) => diagnostics.push(format!(
                "failed to read managed zone schema manifest {}: {error}",
                candidate.display()
            )),
        }
    }
    loaded
}

fn decode_schema_declaration(decl: &ZoneSchemaDeclaration) -> Result<(SettingSchema, ZoneResolveMode), String> {
    let value = acacia_binary::binary_value::decode(&decl.schema).map_err(|err| err.to_string())?;
    let body: SchemaBody = acacia_binary::from_value(value).map_err(|err| err.to_string())?;
    let (schema, resolve_mode) = body.into_parts();
    schema.validate().map_err(|err| err.to_string())?;
    Ok((schema, resolve_mode))
}

fn register_declaration(
    registry: &ZoneOverrideRegistry,
    entries: &mut BTreeMap<String, DiscoveredZoneSchema>,
    diagnostics: &mut Vec<String>,
    decl: &ZoneSchemaDeclaration,
    origin: ZoneSchemaOrigin,
) {
    let (schema, resolve_mode) = match decode_schema_declaration(decl) {
        Ok(decoded) => decoded,
        Err(error) => {
            diagnostics.push(format!("invalid zone schema from '{}': {error}", decl.owner));
            return;
        }
    };
    if let Some(existing) = entries.get(&schema.type_name) {
        if existing.schema != schema || existing.resolve_mode != resolve_mode {
            diagnostics.push(format!(
                "duplicate zone schema '{}' from '{}' ignored (already provided by '{}')",
                schema.type_name, decl.owner, existing.owner
            ));
        }
        return;
    }
    if register_one_schema(registry, &decl.owner, &schema, resolve_mode, diagnostics) {
        entries.insert(
            schema.type_name.clone(),
            DiscoveredZoneSchema {
                owner: decl.owner.clone(),
                origin,
                schema,
                resolve_mode,
            },
        );
    }
}

fn register_one_schema(
    registry: &ZoneOverrideRegistry,
    owner: &str,
    schema: &SettingSchema,
    resolve_mode: ZoneResolveMode,
    diagnostics: &mut Vec<String>,
) -> bool {
    let batch = match acacia_zone::engine::begin_zone_registration(registry, owner) {
        Ok(batch) => batch,
        Err(error) => {
            diagnostics.push(format!(
                "failed to begin zone schema registration for '{owner}': {error}"
            ));
            return false;
        }
    };
    if let Err(error) = batch.register_schema(schema.clone(), resolve_mode) {
        diagnostics.push(format!("failed to stage zone schema '{}': {error}", schema.type_name));
        batch.abort();
        return false;
    }
    if let Err(error) = batch.commit() {
        diagnostics.push(format!("failed to commit zone schema '{}': {error}", schema.type_name));
        return false;
    }
    true
}

fn parse_managed_schemas(source_label: &str, json_text: &str) -> Result<Vec<(SettingSchema, ZoneResolveMode)>, String> {
    let manifest: ManagedManifest = serde_json::from_str(json_text)
        .map_err(|error| format!("invalid managed zone schema manifest {source_label}: {error}"))?;
    if manifest.schema_version != MANAGED_ZONE_MANIFEST_SCHEMA {
        return Err(format!(
            "managed zone schema manifest {source_label} has unsupported schemaVersion {}; \
             expected {MANAGED_ZONE_MANIFEST_SCHEMA}",
            manifest.schema_version
        ));
    }
    manifest
        .schemas
        .into_iter()
        .map(|entry| build_managed_schema(source_label, entry))
        .collect()
}

fn build_managed_schema(source_label: &str, entry: ManagedSchema) -> Result<(SettingSchema, ZoneResolveMode), String> {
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
        built.validate().map_err(|err| {
            format!(
                "invalid managed zone schema '{}' in {source_label}: {err}",
                entry.type_name
            )
        })?;
        fields.push(built);
    }
    let resolve_mode = entry.resolve_mode;
    SettingSchema::new(entry.type_name.clone(), fields)
        .map(|schema| (schema, resolve_mode))
        .map_err(|err| {
            format!(
                "invalid managed zone schema '{}' in {source_label}: {err}",
                entry.type_name
            )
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

#[allow(dead_code)]
fn _unused_path_ref(_: &PathBuf) {}
