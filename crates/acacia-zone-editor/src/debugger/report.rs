//! Shared zone snapshot/query evaluation report for both live Play inspection and session fallback.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use acacia_core::{SettingBlock, SettingSchema, SettingValue};
use acacia_ecs::{Entity, Name, World, WorldTransform2D, WorldTransform3D};
use acacia_node::NodeComponentRegistry;
use acacia_zone::{ZoneLayerMask, ZoneOverrideRegistry, ZoneQuery2D, ZoneQuery3D, ZoneResolveMode};
use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};

/// Inspection domain string emitted by `ZoneInspectionProvider`.
pub const ZONE_INSPECTION_DOMAIN: &str = "acacia.zone";

/// Whether a report came from live Play simulation or authoring Session fallback.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum ZoneDebugSourceKind {
    RuntimePlay,
    SessionFallback,
}

/// Serializable dimension tag mirroring `acacia_zone::ZoneDimension`.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum ZoneDebugDimension {
    TwoD,
    ThreeD,
}

impl From<acacia_zone::ZoneDimension> for ZoneDebugDimension {
    fn from(dim: acacia_zone::ZoneDimension) -> Self {
        match dim {
            acacia_zone::ZoneDimension::TwoD => Self::TwoD,
            acacia_zone::ZoneDimension::ThreeD => Self::ThreeD,
        }
    }
}

/// Packs `(generation, index)` into a stable 64-bit entity identifier.
pub fn entity_bits(entity: Entity) -> u64 {
    (u64::from(entity.generation()) << 32) | u64::from(entity.index())
}

/// Requested evaluation target for a zone query debug capture.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ZoneDebugQueryRequest {
    pub dimension: Option<ZoneDebugDimension>,
    pub point: Option<[f32; 3]>,
    pub layers: Option<u32>,
    pub anchor_index: Option<usize>,
    pub type_filter: Option<String>,
}

/// Failure decoding a zone inspection query payload.
#[derive(Debug)]
pub enum ZoneDebugQueryError {
    InvalidJson(serde_json::Error),
}

impl std::fmt::Display for ZoneDebugQueryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidJson(error) => write!(f, "invalid zone inspection query JSON: {error}"),
        }
    }
}

impl std::error::Error for ZoneDebugQueryError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidJson(error) => Some(error),
        }
    }
}

impl ZoneDebugQueryRequest {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, ZoneDebugQueryError> {
        if bytes.is_empty() {
            return Ok(Self::default());
        }
        serde_json::from_slice(bytes).map_err(ZoneDebugQueryError::InvalidJson)
    }
}

/// Discovered anchor component carrying `ZoneLayers` and an optional `ZoneAnchor` target.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ZoneAnchorReport {
    pub entity_bits: u64,
    pub entity_name: String,
    pub component: String,
    pub dimension: ZoneDebugDimension,
    pub position: [f32; 3],
    pub layers: u32,
    pub anchor_target: Option<String>,
}

/// Resolved value and override status for one field of an override type block.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ZoneDebugFieldReport {
    pub name: String,
    pub label: String,
    pub units: String,
    pub overrides: bool,
    pub value_display: String,
}

/// One source zone's contribution (active or filtered/ineligible) to a query.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ZoneContributionReport {
    pub source_bits: u64,
    pub source_name: String,
    pub profile_id: String,
    pub priority: i32,
    pub is_global: bool,
    pub layer_matched: bool,
    pub type_eligible: bool,
    pub factor: f32,
    pub resolved_weight: f64,
    pub fields: Vec<ZoneDebugFieldReport>,
}

/// Resolved state of one registered override type at the queried point and layer mask.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ZoneTypeResolutionReport {
    pub type_name: String,
    pub resolve_mode: ZoneResolveMode,
    pub base_fields: Vec<ZoneDebugFieldReport>,
    pub resolved_fields: Vec<ZoneDebugFieldReport>,
    pub contributions: Vec<ZoneContributionReport>,
}

/// Complete zone query debug capture across snapshots, anchors, and per-type contributions.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ZoneQueryDebugReport {
    pub source_kind: ZoneDebugSourceKind,
    pub dimension: ZoneDebugDimension,
    pub point: [f32; 3],
    pub layers: u32,
    pub snapshot_revision_2d: u64,
    pub snapshot_revision_3d: u64,
    pub active_snapshot_revision: u64,
    pub zone_count_2d: usize,
    pub zone_count_3d: usize,
    pub schema_count: usize,
    pub schema_revision: u64,
    pub anchors: Vec<ZoneAnchorReport>,
    pub selected_anchor: Option<usize>,
    pub types: Vec<ZoneTypeResolutionReport>,
    pub diagnostics: Vec<String>,
}

/// Evaluates `request` against `world`'s live `Zones` snapshots and `ZoneOverrideRegistry`.
pub fn build_zone_debug_report(
    world: &World,
    request: &ZoneDebugQueryRequest,
    source_kind: ZoneDebugSourceKind,
) -> ZoneQueryDebugReport {
    let anchors = discover_world_anchors(world);
    build_zone_debug_report_with_anchors(world, request, source_kind, anchors)
}

/// Evaluates `request` against `world` with a precomputed anchor list.
pub fn build_zone_debug_report_with_anchors(
    world: &World,
    request: &ZoneDebugQueryRequest,
    source_kind: ZoneDebugSourceKind,
    anchors: Vec<ZoneAnchorReport>,
) -> ZoneQueryDebugReport {
    let mut diagnostics = Vec::new();
    let snap_2d = acacia_zone::engine::snapshot_2d(world);
    let snap_3d = acacia_zone::engine::snapshot_3d(world);
    let rev_2d = snap_2d.revision();
    let rev_3d = snap_3d.revision();
    let count_2d = snap_2d.zone_count();
    let count_3d = snap_3d.zone_count();

    let selected_anchor = request
        .anchor_index
        .filter(|&i| i < anchors.len())
        .or_else(|| (!anchors.is_empty()).then_some(0));

    let dimension = request.dimension.unwrap_or_else(|| {
        selected_anchor.map(|i| anchors[i].dimension).unwrap_or_else(|| {
            if count_2d > 0 && count_3d == 0 {
                ZoneDebugDimension::TwoD
            } else {
                ZoneDebugDimension::ThreeD
            }
        })
    });

    let point = request
        .point
        .unwrap_or_else(|| selected_anchor.map(|i| anchors[i].position).unwrap_or([0.0, 0.0, 0.0]));
    let layers_bits = request.layers.unwrap_or_else(|| {
        selected_anchor
            .map(|i| anchors[i].layers)
            .unwrap_or(ZoneLayerMask::ALL.value())
    });
    let mask = ZoneLayerMask::new(layers_bits);

    let (schemas, schema_revision, registry) = match world.get_resource::<ZoneOverrideRegistry>() {
        Some(reg) => {
            let mut list = reg.schemas();
            list.sort_by(|a, b| a.0.type_name.cmp(&b.0.type_name));
            let revision = compute_schema_revision(&list);
            (list, revision, Some(reg))
        }
        None => {
            diagnostics.push("ZoneOverrideRegistry resource is not installed in world.".to_string());
            (Vec::new(), 0, None)
        }
    };

    let mut types = Vec::new();
    let active_snapshot_revision = match dimension {
        ZoneDebugDimension::TwoD => rev_2d,
        ZoneDebugDimension::ThreeD => rev_3d,
    };

    if let Some(reg) = registry {
        match dimension {
            ZoneDebugDimension::TwoD => match snap_2d.query(Vec2::new(point[0], point[1]), mask) {
                Ok(query) => {
                    for (schema, _) in &schemas {
                        if let Some(filter) = &request.type_filter
                            && &schema.type_name != filter
                        {
                            continue;
                        }
                        match evaluate_type_2d(
                            world,
                            &snap_2d,
                            &query,
                            &reg,
                            schema,
                            Vec2::new(point[0], point[1]),
                            mask,
                        ) {
                            Ok(report) => types.push(report),
                            Err(err) => diagnostics.push(err),
                        }
                    }
                }
                Err(err) => diagnostics.push(format!("2D zone query failed: {err}")),
            },
            ZoneDebugDimension::ThreeD => match snap_3d.query(Vec3::from_array(point), mask) {
                Ok(query) => {
                    for (schema, _) in &schemas {
                        if let Some(filter) = &request.type_filter
                            && &schema.type_name != filter
                        {
                            continue;
                        }
                        match evaluate_type_3d(world, &snap_3d, &query, &reg, schema, Vec3::from_array(point), mask) {
                            Ok(report) => types.push(report),
                            Err(err) => diagnostics.push(err),
                        }
                    }
                }
                Err(err) => diagnostics.push(format!("3D zone query failed: {err}")),
            },
        }
    }

    ZoneQueryDebugReport {
        source_kind,
        dimension,
        point,
        layers: layers_bits,
        snapshot_revision_2d: rev_2d,
        snapshot_revision_3d: rev_3d,
        active_snapshot_revision,
        zone_count_2d: count_2d,
        zone_count_3d: count_3d,
        schema_count: schemas.len(),
        schema_revision,
        anchors,
        selected_anchor,
        types,
        diagnostics,
    }
}

fn evaluate_type_2d(
    world: &World,
    snapshot: &acacia_zone::ZoneSnapshot2D,
    query: &ZoneQuery2D<'_>,
    registry: &ZoneOverrideRegistry,
    schema: &SettingSchema,
    point: Vec2,
    mask: ZoneLayerMask,
) -> Result<ZoneTypeResolutionReport, String> {
    let binding = registry.bind(&schema.type_name).map_err(|e| e.to_string())?;
    let base = SettingBlock::try_from(&binding).map_err(|e| e.to_string())?;
    let active_contribs = query
        .contributions::<SettingBlock>(&binding, None)
        .map_err(|e| e.to_string())?;
    let resolved = query
        .resolve::<SettingBlock>(&binding, base.clone(), None)
        .map_err(|e| e.to_string())?;

    let mut raw_rows: Vec<_> = snapshot.raw_rows().collect();
    raw_rows.sort_by_key(|row| std::cmp::Reverse(row.priority));
    let mut contributions = build_active_contributions(world, &active_contribs, schema);

    for row in raw_rows {
        let bits = entity_bits(row.entity);
        if contributions.iter().any(|c| c.source_bits == bits) {
            continue;
        }
        let layer_matched = (row.layers.value() & mask.value()) != 0;
        let has_override = snapshot
            .raw_override(&binding, row.profile_slot)
            .ok()
            .flatten()
            .is_some();
        let is_global = row.geometry.is_none();
        let factor = if !layer_matched {
            0.0
        } else if let Some(geom) = row.geometry {
            let proj = geom.project(point);
            if proj.distance <= 0.0 {
                row.weight
            } else if row.blend_distance > 0.0 {
                row.weight * (1.0 - proj.distance / row.blend_distance).max(0.0)
            } else {
                0.0
            }
        } else {
            row.weight
        };
        contributions.push(ZoneContributionReport {
            source_bits: bits,
            source_name: entity_label(world, row.entity),
            profile_id: String::new(),
            priority: row.priority,
            is_global,
            layer_matched,
            type_eligible: has_override,
            factor,
            resolved_weight: 0.0,
            fields: Vec::new(),
        });
    }

    Ok(finalize_type_report(
        schema,
        binding.resolve_mode(),
        &base,
        &resolved,
        contributions,
    ))
}

fn evaluate_type_3d(
    world: &World,
    snapshot: &acacia_zone::ZoneSnapshot3D,
    query: &ZoneQuery3D<'_>,
    registry: &ZoneOverrideRegistry,
    schema: &SettingSchema,
    point: Vec3,
    mask: ZoneLayerMask,
) -> Result<ZoneTypeResolutionReport, String> {
    let binding = registry.bind(&schema.type_name).map_err(|e| e.to_string())?;
    let base = SettingBlock::try_from(&binding).map_err(|e| e.to_string())?;
    let active_contribs = query
        .contributions::<SettingBlock>(&binding, None)
        .map_err(|e| e.to_string())?;
    let resolved = query
        .resolve::<SettingBlock>(&binding, base.clone(), None)
        .map_err(|e| e.to_string())?;

    let mut raw_rows: Vec<_> = snapshot.raw_rows().collect();
    raw_rows.sort_by_key(|row| std::cmp::Reverse(row.priority));
    let mut contributions = build_active_contributions(world, &active_contribs, schema);

    for row in raw_rows {
        let bits = entity_bits(row.entity);
        if contributions.iter().any(|c| c.source_bits == bits) {
            continue;
        }
        let layer_matched = (row.layers.value() & mask.value()) != 0;
        let has_override = snapshot
            .raw_override(&binding, row.profile_slot)
            .ok()
            .flatten()
            .is_some();
        let is_global = row.geometry.is_none();
        let factor = if !layer_matched {
            0.0
        } else if let Some(geom) = row.geometry {
            let proj = geom.project(point);
            if proj.distance <= 0.0 {
                row.weight
            } else if row.blend_distance > 0.0 {
                row.weight * (1.0 - proj.distance / row.blend_distance).max(0.0)
            } else {
                0.0
            }
        } else {
            row.weight
        };
        contributions.push(ZoneContributionReport {
            source_bits: bits,
            source_name: entity_label(world, row.entity),
            profile_id: String::new(),
            priority: row.priority,
            is_global,
            layer_matched,
            type_eligible: has_override,
            factor,
            resolved_weight: 0.0,
            fields: Vec::new(),
        });
    }

    Ok(finalize_type_report(
        schema,
        binding.resolve_mode(),
        &base,
        &resolved,
        contributions,
    ))
}

fn finalize_type_report(
    schema: &SettingSchema,
    resolve_mode: ZoneResolveMode,
    base: &SettingBlock,
    resolved: &SettingBlock,
    contributions: Vec<ZoneContributionReport>,
) -> ZoneTypeResolutionReport {
    let mut resolved_fields = extract_block_fields(resolved, schema);
    for field in &mut resolved_fields {
        if !field.overrides {
            field.overrides = contributions.iter().any(|c| {
                c.layer_matched
                    && c.type_eligible
                    && (c.resolved_weight > 0.0 || c.factor > 0.0)
                    && c.fields.iter().any(|cf| cf.name == field.name && cf.overrides)
            });
        }
    }
    ZoneTypeResolutionReport {
        type_name: schema.type_name.clone(),
        resolve_mode,
        base_fields: extract_block_fields(base, schema),
        resolved_fields,
        contributions,
    }
}

fn build_active_contributions(
    world: &World,
    contribs: &[acacia_zone::ZoneContribution<SettingBlock>],
    schema: &SettingSchema,
) -> Vec<ZoneContributionReport> {
    contribs
        .iter()
        .map(|entry| ZoneContributionReport {
            source_bits: entity_bits(entry.source),
            source_name: entity_label(world, entry.source),
            profile_id: entry.profile.id().to_string(),
            priority: entry.priority,
            is_global: entry.is_global,
            layer_matched: true,
            type_eligible: true,
            factor: entry.factor,
            resolved_weight: entry.resolved_weight,
            fields: extract_block_fields(&entry.value, schema),
        })
        .collect()
}

fn extract_block_fields(block: &SettingBlock, schema: &SettingSchema) -> Vec<ZoneDebugFieldReport> {
    schema
        .fields
        .iter()
        .map(|field| {
            let entry = block.get(&field.name).ok();
            let overrides = entry.as_ref().is_some_and(|v| v.overrides);
            let value_display = entry
                .as_ref()
                .map(|v| format_debug_value(&v.value, field))
                .unwrap_or_default();
            ZoneDebugFieldReport {
                name: field.name.clone(),
                label: field.label.clone(),
                units: field.units.clone(),
                overrides,
                value_display,
            }
        })
        .collect()
}

fn format_debug_value(value: &SettingValue, field: &acacia_core::SettingField) -> String {
    match value {
        SettingValue::Bool(v) => v.to_string(),
        SettingValue::I32(v) => v.to_string(),
        SettingValue::U32(v) => v.to_string(),
        SettingValue::F32(v) => format!("{v:.3}"),
        SettingValue::Vec2(v) => format!("[{:.3}, {:.3}]", v.x, v.y),
        SettingValue::Vec3(v) => format!("[{:.3}, {:.3}, {:.3}]", v.x, v.y, v.z),
        SettingValue::Vec4(v) => format!("[{:.3}, {:.3}, {:.3}, {:.3}]", v.x, v.y, v.z, v.w),
        SettingValue::Color(c) => format!("[{:.3}, {:.3}, {:.3}, {:.3}]", c.r, c.g, c.b, c.a),
        SettingValue::Enum(raw) => field
            .enum_values
            .iter()
            .find(|c| c.value == *raw)
            .map(|c| c.name.clone())
            .unwrap_or_else(|| raw.to_string()),
        SettingValue::AssetReference(id) => id.to_string(),
        SettingValue::NameReference(name) => name.clone(),
    }
}

/// Discovers camera/listener/custom anchor components carrying a `ZoneLayers` field
/// attribute without directly depending on rendering or audio crates.
pub fn discover_world_anchors(world: &World) -> Vec<ZoneAnchorReport> {
    let Some(registry) = world.get_resource::<NodeComponentRegistry>() else {
        return Vec::new();
    };
    let mut descriptors = Vec::new();
    for desc in registry.descriptors() {
        let name = desc.component_descriptor.name.as_str();
        if name == "Zone2D" || name == "Zone3D" {
            continue;
        }
        let zone_layers_field = desc
            .component_descriptor
            .fields
            .iter()
            .find(|f| f.attributes.iter().any(|a| a.name == "ZoneLayers"))
            .map(|f| f.name.clone());
        let Some(layers_field) = zone_layers_field else {
            continue;
        };
        let anchor_field = desc
            .component_descriptor
            .fields
            .iter()
            .find(|f| f.name == "ZoneAnchor")
            .map(|f| f.name.clone());
        descriptors.push((desc, layers_field, anchor_field));
    }

    let mut anchors = Vec::new();
    for entity in world.entities() {
        for (desc, layers_field, anchor_field) in &descriptors {
            if !world.has_component_by_id(entity, desc.type_id) {
                continue;
            }
            let Some(serialize_fn) = desc.serialize_fn.as_ref() else {
                continue;
            };
            let Ok(Some(acacia_binary::Value::Table(table))) = serialize_fn(world, entity) else {
                continue;
            };
            let layers = table
                .get(layers_field)
                .and_then(acacia_binary::Value::as_integer)
                .map(|v| v as u32)
                .unwrap_or(ZoneLayerMask::ALL.value());
            let anchor_target_id = anchor_field
                .as_deref()
                .and_then(|field| table.get(field))
                .and_then(acacia_binary::Value::as_str)
                .filter(|s| !s.is_empty())
                .map(str::to_string);
            let target_entity = anchor_target_id
                .as_deref()
                .and_then(|raw| raw.parse::<acacia_core::AssetId>().ok())
                .and_then(|id| world.lookup_by_id(id.value()))
                .unwrap_or(entity);

            let (dimension, position) = entity_position(world, target_entity, desc.component_descriptor.dimension);
            anchors.push(ZoneAnchorReport {
                entity_bits: entity_bits(entity),
                entity_name: entity_label(world, entity),
                component: desc.component_descriptor.name.clone(),
                dimension,
                position,
                layers,
                anchor_target: anchor_target_id,
            });
        }
    }
    anchors
}

fn entity_position(
    world: &World,
    entity: Entity,
    desc_dim: acacia_api_desc::ComponentDimension,
) -> (ZoneDebugDimension, [f32; 3]) {
    let is_2d = matches!(desc_dim, acacia_api_desc::ComponentDimension::Requires2D);
    if is_2d {
        if let Some(tx) = world.get_component::<WorldTransform2D>(entity) {
            return (ZoneDebugDimension::TwoD, [tx.position().x, tx.position().y, 0.0]);
        }
        return (ZoneDebugDimension::TwoD, [0.0, 0.0, 0.0]);
    }
    if let Some(tx) = world.get_component::<WorldTransform3D>(entity) {
        return (ZoneDebugDimension::ThreeD, tx.position().to_array());
    }
    if let Some(tx) = world.get_component::<WorldTransform2D>(entity) {
        return (ZoneDebugDimension::TwoD, [tx.position().x, tx.position().y, 0.0]);
    }
    (ZoneDebugDimension::ThreeD, [0.0, 0.0, 0.0])
}

fn entity_label(world: &World, entity: Entity) -> String {
    world
        .get_component::<Name>(entity)
        .map(|name| name.0.clone())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| format!("Entity({})", entity.index()))
}

fn compute_schema_revision(schemas: &[(SettingSchema, ZoneResolveMode)]) -> u64 {
    let mut hasher = DefaultHasher::new();
    schemas.len().hash(&mut hasher);
    for (schema, resolve_mode) in schemas {
        schema.type_name.hash(&mut hasher);
        format!("{resolve_mode:?}").hash(&mut hasher);
        schema.fields.len().hash(&mut hasher);
        for field in &schema.fields {
            field.name.hash(&mut hasher);
            format!("{:?}", field.value_kind).hash(&mut hasher);
        }
    }
    hasher.finish()
}
