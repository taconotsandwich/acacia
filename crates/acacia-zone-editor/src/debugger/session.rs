//! Session fallback zone query evaluator from authored `EditorState` and `.acaciadata` profiles.

use acacia_core::engine::{ToGlam, ToScript};
use acacia_zone::engine::ZoneProfileHandle;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

use acacia_app::ZoneLayerSettings;
use acacia_asset::ProjectImportStore;
use acacia_core::AssetId;
use acacia_ecs::{Entity, Name, World, WorldTransform2D, WorldTransform3D};
use acacia_editor::state::{EditorPanelSnapshot, EditorState, Node, NodeDimension};
use acacia_loader::Handle;
use acacia_node::node_component::{DescriptorFieldGroup, OptionalCurveField};
use acacia_zone::engine::{install_zones, prepare_zones};
use acacia_zone::{Zone2D, Zone3D, ZoneLayerMask, ZoneOverrideRegistry, ZoneProfile, ZoneShape2D, ZoneShape3D};
use glam::{Quat, Vec2, Vec3};

use crate::profile::document::ZoneProfileDocument;
use crate::profile::schema::ZoneSchemaCatalog;

use super::report::{
    ZoneAnchorReport, ZoneDebugDimension, ZoneDebugQueryRequest, ZoneDebugSourceKind, ZoneQueryDebugReport,
    build_zone_debug_report_with_anchors, entity_bits,
};

/// Evaluates a zone query against authored [`EditorState`] nodes and on-disk `.acaciadata`
/// zone profiles when no live Play session is attached.
pub fn evaluate_session_state(state: &EditorState, request: &ZoneDebugQueryRequest) -> ZoneQueryDebugReport {
    let project_dir = (!state.project_path().is_empty()).then(|| Path::new(state.project_path()));
    let descriptors = state
        .component_manifest()
        .map_or(&[][..], |manifest| manifest.components.as_slice());
    evaluate_nodes_and_project(state.expanded_nodes(), descriptors, project_dir, request)
}

/// Evaluates a zone query against an [`EditorPanelSnapshot`] when Play is inactive.
pub fn evaluate_snapshot(
    snapshot: &EditorPanelSnapshot,
    project_dir: Option<&Path>,
    request: &ZoneDebugQueryRequest,
) -> ZoneQueryDebugReport {
    evaluate_nodes_and_project(&snapshot.nodes, &snapshot.component_descriptors, project_dir, request)
}

fn evaluate_nodes_and_project(
    nodes: &[Arc<Node>],
    descriptors: &[acacia_api_desc::ComponentDescriptor],
    project_dir: Option<&Path>,
    request: &ZoneDebugQueryRequest,
) -> ZoneQueryDebugReport {
    let mut world = World::new();
    world.insert_resource(acacia_loader::AssetServer::new());
    world.register_component::<Name>("Name");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    let catalog = ZoneSchemaCatalog::discover(project_dir);
    let mut diagnostics = catalog.diagnostics.clone();

    world.insert_resource(catalog.registry.clone());
    install_zones(&mut world);

    let store = project_dir.and_then(|dir| ProjectImportStore::open_immutable(dir).ok());
    let mut loaded_profiles: HashMap<AssetId, Handle<ZoneProfile>> = HashMap::new();

    let node_map: HashMap<&str, &Node> = nodes.iter().map(|n| (n.id.as_str(), &**n)).collect();
    let mut anchors = Vec::new();
    let anchor_descs = collect_anchor_descriptors(descriptors);

    for node in nodes {
        let entity = world.spawn();
        world.add_component(entity, Name(node.name.clone()));

        let pose_2d = world_pose_2d(node.id.as_str(), &node_map, &mut HashSet::new());
        let pose_3d = world_pose_3d(node.id.as_str(), &node_map, &mut HashSet::new());
        world.add_component(entity, pose_2d);
        world.add_component(entity, pose_3d);

        if let Some(zone_val) = node.components.get("Zone2D")
            && let Some(table) = zone_val.as_table()
        {
            let profile = resolve_profile_handle(
                &mut world,
                project_dir,
                store.as_ref(),
                &catalog,
                table.get("Profile"),
                &mut loaded_profiles,
                &mut diagnostics,
            );
            world.add_component(entity, build_zone_2d(table, profile));
        }

        if let Some(zone_val) = node.components.get("Zone3D")
            && let Some(table) = zone_val.as_table()
        {
            let profile = resolve_profile_handle(
                &mut world,
                project_dir,
                store.as_ref(),
                &catalog,
                table.get("Profile"),
                &mut loaded_profiles,
                &mut diagnostics,
            );
            world.add_component(entity, build_zone_3d(table, profile));
        }

        for (comp_name, layers_field, has_anchor_field) in &anchor_descs {
            let Some(table) = node
                .components
                .get(comp_name.as_str())
                .and_then(acacia_binary::Value::as_table)
            else {
                continue;
            };
            let layers = table
                .get(layers_field)
                .and_then(acacia_binary::Value::as_integer)
                .map(|v| v as u32)
                .unwrap_or(ZoneLayerMask::ALL.value());
            let target_id = (*has_anchor_field)
                .then(|| table.get("ZoneAnchor").and_then(acacia_binary::Value::as_str))
                .flatten()
                .filter(|s| !s.is_empty());

            let anchor_node = target_id.and_then(|id| node_map.get(id).copied()).unwrap_or(node);
            let dim = if matches!(anchor_node.dimension, NodeDimension::D2) {
                ZoneDebugDimension::TwoD
            } else {
                ZoneDebugDimension::ThreeD
            };
            let position = match dim {
                ZoneDebugDimension::TwoD => {
                    let p = world_pose_2d(&anchor_node.id, &node_map, &mut HashSet::new());
                    [p.position().x, p.position().y, 0.0]
                }
                ZoneDebugDimension::ThreeD => world_pose_3d(&anchor_node.id, &node_map, &mut HashSet::new())
                    .position()
                    .to_array(),
            };
            anchors.push(ZoneAnchorReport {
                entity_bits: entity_bits(entity),
                entity_name: node.name.clone(),
                component: comp_name.clone(),
                dimension: dim,
                position,
                layers,
                anchor_target: target_id.map(str::to_string),
            });
        }
    }

    prepare_zones(&mut world);
    let mut report =
        build_zone_debug_report_with_anchors(&world, request, ZoneDebugSourceKind::SessionFallback, anchors);
    report.diagnostics.splice(0..0, diagnostics);
    let _ = std::mem::size_of::<Entity>();
    let _ = std::mem::size_of::<ZoneOverrideRegistry>();
    let _ = std::mem::size_of::<ZoneLayerSettings>();
    report
}

fn collect_anchor_descriptors(descriptors: &[acacia_api_desc::ComponentDescriptor]) -> Vec<(String, String, bool)> {
    descriptors
        .iter()
        .filter(|d| d.name != "Zone2D" && d.name != "Zone3D")
        .filter_map(|d| {
            let layers = d
                .fields
                .iter()
                .find(|f| f.attributes.iter().any(|a| a.name == "ZoneLayers"))?
                .name
                .clone();
            let has_anchor = d.fields.iter().any(|f| f.name == "ZoneAnchor");
            Some((d.name.clone(), layers, has_anchor))
        })
        .collect()
}

fn resolve_profile_id(value: Option<&acacia_binary::Value>, store: Option<&ProjectImportStore>) -> AssetId {
    let Some(raw) = value.and_then(acacia_binary::Value::as_str) else {
        return AssetId::NIL;
    };
    if raw.is_empty() {
        return AssetId::NIL;
    }
    if let Ok(id) = raw.parse::<AssetId>() {
        return id;
    }
    if let Some(store) = store
        && let Some(entry) = store
            .registry()
            .lookup_by_path(raw)
            .or_else(|| store.registry().lookup_by_path(raw.trim_start_matches("assets/")))
    {
        return entry.id();
    }
    AssetId::NIL
}

fn resolve_profile_handle(
    world: &mut World,
    project_dir: Option<&Path>,
    store: Option<&ProjectImportStore>,
    catalog: &ZoneSchemaCatalog,
    profile_value: Option<&acacia_binary::Value>,
    loaded_profiles: &mut HashMap<AssetId, Handle<ZoneProfile>>,
    diagnostics: &mut Vec<String>,
) -> Handle<ZoneProfile> {
    let profile_id = resolve_profile_id(profile_value, store);
    if profile_id == AssetId::NIL {
        return Handle::new(AssetId::NIL);
    }
    if let Some(existing) = loaded_profiles.get(&profile_id) {
        return existing.clone();
    }
    let handle = project_dir
        .map(|dir| publish_authored_profile(world, dir, store, catalog, profile_id, diagnostics))
        .unwrap_or_else(|| acacia_zone::engine::load_zone_profile(world, profile_id));
    loaded_profiles.insert(profile_id, handle.clone());
    handle
}

fn publish_authored_profile(
    world: &mut World,
    project_dir: &Path,
    store: Option<&ProjectImportStore>,
    catalog: &ZoneSchemaCatalog,
    asset_id: AssetId,
    diagnostics: &mut Vec<String>,
) -> Handle<ZoneProfile> {
    let Some(store) = store else {
        return Handle::new(asset_id);
    };
    let Some(entry) = store.registry().lookup(asset_id) else {
        diagnostics.push(format!(
            "Zone profile asset '{asset_id}' was not found in project registry."
        ));
        return Handle::new(asset_id);
    };
    let rel = entry.path().split('#').next().unwrap_or(entry.path());
    let candidate = if project_dir.join(rel).is_file() {
        project_dir.join(rel)
    } else {
        project_dir.join("assets").join(rel)
    };
    let Ok(text) = std::fs::read_to_string(&candidate) else {
        diagnostics.push(format!("Failed to read zone profile asset {}", candidate.display()));
        return Handle::new(asset_id);
    };
    match ZoneProfileDocument::parse(&text, catalog).and_then(|doc| doc.decode_profile(&catalog.registry)) {
        Ok(profile) => match acacia_zone::engine::publish_zone_profile(&profile, world, asset_id) {
            Ok(handle) => handle,
            Err(err) => {
                diagnostics.push(format!("Failed to publish zone profile {asset_id}: {err}"));
                Handle::new(asset_id)
            }
        },
        Err(err) => {
            diagnostics.push(format!("Failed to load zone profile {}: {err}", candidate.display()));
            Handle::new(asset_id)
        }
    }
}

fn build_zone_2d(table: &acacia_binary::Table, profile: Handle<ZoneProfile>) -> Zone2D {
    let shape = match table
        .get("Shape")
        .and_then(acacia_binary::Value::as_str)
        .unwrap_or("Global")
    {
        "Rect" => ZoneShape2D::Rect {
            size: parse_vec2(table.get("Size")).unwrap_or(Vec2::ONE).to_script(),
        },
        "Circle" => ZoneShape2D::Circle {
            radius: table
                .get("Radius")
                .and_then(acacia_binary::Value::as_float)
                .unwrap_or(0.5) as f32,
        },
        "Capsule" => ZoneShape2D::Capsule {
            radius: table
                .get("Radius")
                .and_then(acacia_binary::Value::as_float)
                .unwrap_or(0.5) as f32,
            half_height: table
                .get("HalfHeight")
                .and_then(acacia_binary::Value::as_float)
                .unwrap_or(0.5) as f32,
        },
        "Polygon" => ZoneShape2D::Polygon {
            points: table
                .get("Points")
                .and_then(acacia_binary::Value::as_array)
                .map(|arr| arr.iter().filter_map(|v| parse_vec2(Some(v)).to_script()).collect())
                .unwrap_or_default(),
        },
        _ => ZoneShape2D::Global,
    };
    Zone2D::default()
        .with_shape(shape)
        .with_priority(
            table
                .get("Priority")
                .and_then(acacia_binary::Value::as_integer)
                .unwrap_or(0) as i32,
        )
        .with_blend_distance(
            table
                .get("BlendDistance")
                .and_then(acacia_binary::Value::as_float)
                .unwrap_or(0.0) as f32,
        )
        .with_weight(
            table
                .get("Weight")
                .and_then(acacia_binary::Value::as_float)
                .unwrap_or(1.0) as f32,
        )
        .with_layers(
            table
                .get("Layers")
                .and_then(acacia_binary::Value::as_integer)
                .unwrap_or(1) as u32,
        )
        .with_falloff(OptionalCurveField::decode_group("Zone2D", "Falloff", table).unwrap_or_default())
        .with_profile_handle(profile)
}

fn build_zone_3d(table: &acacia_binary::Table, profile: Handle<ZoneProfile>) -> Zone3D {
    let shape = match table
        .get("Shape")
        .and_then(acacia_binary::Value::as_str)
        .unwrap_or("Global")
    {
        "Box" => ZoneShape3D::Box {
            size: parse_vec3(table.get("Size")).unwrap_or(Vec3::ONE).to_script(),
        },
        "Sphere" => ZoneShape3D::Sphere {
            radius: table
                .get("Radius")
                .and_then(acacia_binary::Value::as_float)
                .unwrap_or(0.5) as f32,
        },
        "Capsule" => ZoneShape3D::Capsule {
            radius: table
                .get("Radius")
                .and_then(acacia_binary::Value::as_float)
                .unwrap_or(0.5) as f32,
            half_height: table
                .get("HalfHeight")
                .and_then(acacia_binary::Value::as_float)
                .unwrap_or(0.5) as f32,
        },
        "Cylinder" => ZoneShape3D::Cylinder {
            radius: table
                .get("Radius")
                .and_then(acacia_binary::Value::as_float)
                .unwrap_or(0.5) as f32,
            half_height: table
                .get("HalfHeight")
                .and_then(acacia_binary::Value::as_float)
                .unwrap_or(0.5) as f32,
        },
        "ConvexHull" => ZoneShape3D::ConvexHull {
            points: table
                .get("Points")
                .and_then(acacia_binary::Value::as_array)
                .map(|arr| arr.iter().filter_map(|v| parse_vec3(Some(v)).to_script()).collect())
                .unwrap_or_default(),
        },
        _ => ZoneShape3D::Global,
    };
    Zone3D::default()
        .with_shape(shape)
        .with_priority(
            table
                .get("Priority")
                .and_then(acacia_binary::Value::as_integer)
                .unwrap_or(0) as i32,
        )
        .with_blend_distance(
            table
                .get("BlendDistance")
                .and_then(acacia_binary::Value::as_float)
                .unwrap_or(0.0) as f32,
        )
        .with_weight(
            table
                .get("Weight")
                .and_then(acacia_binary::Value::as_float)
                .unwrap_or(1.0) as f32,
        )
        .with_layers(
            table
                .get("Layers")
                .and_then(acacia_binary::Value::as_integer)
                .unwrap_or(1) as u32,
        )
        .with_falloff(OptionalCurveField::decode_group("Zone3D", "Falloff", table).unwrap_or_default())
        .with_profile_handle(profile)
}

fn world_pose_2d(id: &str, nodes: &HashMap<&str, &Node>, visited: &mut HashSet<String>) -> WorldTransform2D {
    if !visited.insert(id.to_string()) {
        return WorldTransform2D::identity();
    }
    let Some(node) = nodes.get(id) else {
        return WorldTransform2D::identity();
    };
    let local = node.transform_2d.as_ref().cloned().unwrap_or_default();
    let local_pos = Vec2::from_array(local.position);
    let local_rot = local.rotation;
    let local_scale = Vec2::from_array(local.scale);
    let Some(parent_id) = node.parent_id.as_deref() else {
        return acacia_ecs::engine::world_transform_2d(local_pos, local_rot, local_scale);
    };
    let parent = world_pose_2d(parent_id, nodes, visited);
    let scaled = local_pos * parent.scale().to_glam();
    let (s, c) = parent.rotation().sin_cos();
    let rotated = Vec2::new(scaled.x * c - scaled.y * s, scaled.x * s + scaled.y * c);
    acacia_ecs::engine::world_transform_2d(
        parent.position().to_glam() + rotated,
        parent.rotation() + local_rot,
        parent.scale().to_glam() * local_scale,
    )
}

fn world_pose_3d(id: &str, nodes: &HashMap<&str, &Node>, visited: &mut HashSet<String>) -> WorldTransform3D {
    if !visited.insert(id.to_string()) {
        return WorldTransform3D::identity();
    }
    let Some(node) = nodes.get(id) else {
        return WorldTransform3D::identity();
    };
    let pos = Vec3::from_array(node.position);
    let rot = Quat::from_array(node.rotation).normalize();
    let scale = Vec3::from_array(node.scale);
    let Some(parent_id) = node.parent_id.as_deref() else {
        return acacia_ecs::engine::world_transform_3d(pos, rot, scale);
    };
    let parent = world_pose_3d(parent_id, nodes, visited);
    acacia_ecs::engine::world_transform_3d(
        parent.position().to_glam() + parent.rotation().to_glam() * (pos * parent.scale().to_glam()),
        (parent.rotation().to_glam() * rot).normalize(),
        parent.scale().to_glam() * scale,
    )
}

fn parse_vec2(val: Option<&acacia_binary::Value>) -> Option<Vec2> {
    let arr = val?.as_array()?;
    if arr.len() < 2 {
        return None;
    }
    Some(Vec2::new(arr[0].as_float()? as f32, arr[1].as_float()? as f32))
}

fn parse_vec3(val: Option<&acacia_binary::Value>) -> Option<Vec3> {
    let arr = val?.as_array()?;
    if arr.len() < 3 {
        return None;
    }
    Some(Vec3::new(
        arr[0].as_float()? as f32,
        arr[1].as_float()? as f32,
        arr[2].as_float()? as f32,
    ))
}
