//! Turn a loaded world into a bake scene and the probe volumes to bake.

use std::collections::HashMap;

use acacia_core::AssetId;
use acacia_ecs::{Active, Entity, World, WorldTransform3D};
use acacia_light3d::{
    DirectionalLight3D, DiscLight, PointLight3D, ProbeVolume, RectLight, SpotLight3D, luminous_intensity,
};
use acacia_material::{LitMaterial, MaterialStore, PbrMaterial, StylizedMaterial, UnlitMaterial};
use acacia_render3d::components::{MaterialId, MeshFilter, MeshRenderer};
use glam::{Affine3A, Quat, Vec3};
use uuid::Uuid;

use super::SceneBakeError;
use crate::{BakeLight, BakeMaterial, BakeScene};

/// One probe volume, placed in the world.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct VolumeToBake {
    pub node: Uuid,
    pub volume: ProbeVolume,
    pub position: Vec3,
    pub rotation: Quat,
}

/// The meshes of the active mesh renderers and the active lights. The
/// environment is black.
pub(crate) fn gather_scene(world: &World, names: &HashMap<Entity, String>) -> Result<BakeScene, SceneBakeError> {
    let mut scene = BakeScene::new();
    let store = world.get_resource::<MaterialStore>();
    let mut materials = HashMap::new();
    for (entity, material) in instances::<MeshRenderer, _>(world, |renderer| renderer.material()) {
        let Some(filter) = world.get_component::<MeshFilter>(entity) else {
            continue;
        };
        if acacia_render3d::engine::mesh_filter_handle(&filter).id() == AssetId::NIL {
            continue;
        }
        let name = || names.get(&entity).cloned().unwrap_or_default();
        let mesh = acacia_render3d::engine::mesh_filter_handle(&filter)
            .get()
            .ok_or_else(|| SceneBakeError::MissingMesh { node: name() })?;
        let scene_error = |error| SceneBakeError::Scene { node: name(), error };
        let id = match materials.get(&material) {
            Some(&id) => id,
            None => {
                let id = scene
                    .add_material(bake_material(store.as_deref(), material))
                    .map_err(scene_error)?;
                materials.insert(material, id);
                id
            }
        };
        let positions: Vec<Vec3> = acacia_mesh::engine::positions(&mesh)
            .iter()
            .map(|&p| Vec3::from(p))
            .collect();
        let mesh_indices = acacia_mesh::engine::indices(&mesh);
        let indices: Vec<u32> = if mesh_indices.is_empty() {
            (0..positions.len() as u32).collect()
        } else {
            mesh_indices.to_vec()
        };
        let transform = global(world, entity);
        let transform =
            Affine3A::from_scale_rotation_translation(transform.scale(), transform.rotation(), transform.position());
        scene
            .add_mesh(&positions, &indices, transform, id)
            .map_err(scene_error)?;
    }
    scene.lights = gather_lights(world);
    Ok(scene)
}

/// The active, valid baked probe volumes of loaded nodes, in node order.
pub(crate) fn gather_volumes(
    world: &World,
    nodes: &HashMap<Entity, Uuid>,
    names: &HashMap<Entity, String>,
    warnings: &mut Vec<String>,
) -> Vec<VolumeToBake> {
    let mut volumes = Vec::new();
    for (entity, volume) in instances::<ProbeVolume, _>(world, ProbeVolume::clone) {
        let Some(&node) = nodes.get(&entity) else {
            continue;
        };
        if !acacia_light3d::engine::probe_volume_is_valid(&volume) {
            let name = names.get(&entity).map_or("", String::as_str);
            warnings.push(format!(
                "Skipped probe volume '{name}': its size, spacing or blend distance is invalid."
            ));
            continue;
        }
        let transform = global(world, entity);
        volumes.push(VolumeToBake {
            node,
            volume,
            position: transform.position(),
            rotation: transform.rotation(),
        });
    }
    volumes.sort_by_key(|volume| volume.node);
    volumes
}

/// The active lights, in the renderer's units.
pub(crate) fn gather_lights(world: &World) -> Vec<BakeLight> {
    let mut lights = Vec::new();
    for (entity, light) in instances::<DirectionalLight3D, _>(world, Clone::clone) {
        lights.push(BakeLight::Directional {
            direction: global(world, entity).rotation() * Vec3::Z,
            color: light_color(light.color(), light.use_color_temperature(), light.color_temperature()),
            illuminance: light.intensity(),
            angular_diameter: light.angular_diameter(),
        });
    }
    for (entity, light) in instances::<PointLight3D, _>(world, Clone::clone) {
        lights.push(BakeLight::Point {
            position: global(world, entity).position(),
            color: light_color(light.color(), light.use_color_temperature(), light.color_temperature()),
            intensity: luminous_intensity(light.intensity(), -1.0),
            range: light.range(),
            radius: light.source_radius(),
        });
    }
    for (entity, light) in instances::<SpotLight3D, _>(world, Clone::clone) {
        let transform = global(world, entity);
        let cos_outer = light.outer_angle().cos();
        lights.push(BakeLight::Spot {
            position: transform.position(),
            direction: transform.rotation() * Vec3::Z,
            color: light_color(light.color(), light.use_color_temperature(), light.color_temperature()),
            intensity: luminous_intensity(light.intensity(), cos_outer),
            range: light.range(),
            cos_inner: light.inner_angle().cos(),
            cos_outer,
            radius: light.source_radius(),
        });
    }
    for (entity, light) in instances::<RectLight, _>(world, Clone::clone) {
        let transform = global(world, entity);
        lights.push(BakeLight::Rect {
            center: transform.position(),
            half_u: transform.rotation() * Vec3::X * (light.size().x * 0.5),
            half_v: transform.rotation() * Vec3::Y * (light.size().y * 0.5),
            color: light_color(light.color(), light.use_color_temperature(), light.color_temperature()),
            luminance: light.luminance(),
        });
    }
    for (entity, light) in instances::<DiscLight, _>(world, Clone::clone) {
        let transform = global(world, entity);
        lights.push(BakeLight::Disc {
            center: transform.position(),
            normal: transform.rotation() * Vec3::Z,
            radius: light.radius(),
            color: light_color(light.color(), light.use_color_temperature(), light.color_temperature()),
            luminance: light.luminance(),
        });
    }
    lights
}

/// A material as the bake sees it: Lambertian, with the base colour as
/// albedo (darkened by metalness) and the emissive colour in nits. A
/// renderer whose material is not loaded bakes as the default material.
pub(crate) fn bake_material(store: Option<&MaterialStore>, id: MaterialId) -> BakeMaterial {
    let Some(material) = store.and_then(|store| store.material(id)) else {
        return pbr(&PbrMaterial::default());
    };
    let any = material.as_any();
    let base = |color: acacia_core::Color| BakeMaterial {
        albedo: albedo(color),
        emission: Vec3::ZERO,
        two_sided: material.double_sided(),
    };
    if let Some(material) = any.downcast_ref::<PbrMaterial>() {
        pbr(material)
    } else if let Some(material) = any.downcast_ref::<LitMaterial>() {
        base(material.base_color())
    } else if let Some(material) = any.downcast_ref::<UnlitMaterial>() {
        base(material.base_color())
    } else if let Some(material) = any.downcast_ref::<StylizedMaterial>() {
        base(material.base_color())
    } else {
        BakeMaterial {
            two_sided: material.double_sided(),
            ..pbr(&PbrMaterial::default())
        }
    }
}

fn pbr(material: &PbrMaterial) -> BakeMaterial {
    let emission = Vec3::from(material.emissive_color()) * material.emissive_strength();
    BakeMaterial {
        albedo: albedo(material.base_color()) * (1.0 - material.metallic().clamp(0.0, 1.0)),
        emission: if emission.is_finite() {
            emission.max(Vec3::ZERO)
        } else {
            Vec3::ZERO
        },
        two_sided: material.double_sided(),
    }
}

/// A light's sRGB color as linear light (tinted by its color temperature when enabled).
fn light_color(color: acacia_core::Color, use_color_temperature: bool, color_temperature: f32) -> Vec3 {
    acacia_light3d::engine::linear_light_color(color, use_color_temperature, color_temperature)
}

/// A material's sRGB color as the share of light it reflects.
fn albedo(color: acacia_core::Color) -> Vec3 {
    let light = color.to_linear().truncate();
    if light.is_finite() {
        light.clamp(Vec3::ZERO, Vec3::ONE)
    } else {
        Vec3::ZERO
    }
}

/// Every active instance of `T` with a value read from it, in entity order.
pub(super) fn instances<T: 'static, V>(world: &World, read: impl Fn(&T) -> V) -> Vec<(Entity, V)> {
    let mut found = Vec::new();
    world.for_each_instance::<T>(Active, |entity, component| {
        found.push((entity, read(component)));
    });
    found.sort_by_key(|(entity, _)| *entity);
    found
}

pub(super) fn global(world: &World, entity: Entity) -> WorldTransform3D {
    world
        .get_component::<WorldTransform3D>(entity)
        .map_or_else(WorldTransform3D::identity, |transform| *transform)
}
