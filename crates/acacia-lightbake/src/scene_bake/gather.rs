//! Turn a loaded world into a bake scene and the probe volumes to bake.

use acacia_core::engine::ToGlam;
use std::collections::HashMap;

use acacia_core::{AssetId, ShadowCastingMode};
use acacia_ecs::{Active, Entity, World, WorldTransform3D};
use acacia_light3d::{
    DirectionalLight3D, DiscLight, LightBakeMode, PointLight3D, ProbeVolume, RectLight, SpotLight3D, luminous_intensity,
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

/// Analytic lights gathered from a world, split by bake mode: `Realtime`
/// lights are omitted, `Mixed` lights contribute bounce only, and `Baked`
/// lights contribute both direct and bounce illumination.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct GatheredLights {
    pub(crate) mixed: Vec<BakeLight>,
    pub(crate) baked: Vec<BakeLight>,
}

/// The meshes of the active shadow-casting mesh renderers and the active
/// `Mixed`/`Baked` lights. The environment is black.
pub(crate) fn gather_scene(world: &World, names: &HashMap<Entity, String>) -> Result<BakeScene, SceneBakeError> {
    let mut scene = BakeScene::new();
    let store = world.get_resource::<MaterialStore>();
    let mut materials = HashMap::new();
    for (entity, (material, shadow_mode)) in
        instances::<MeshRenderer, _>(world, |renderer| (renderer.material(), renderer.shadow_casting_mode()))
    {
        if shadow_mode == ShadowCastingMode::Off {
            continue;
        }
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
        let shadows_only = shadow_mode == ShadowCastingMode::ShadowsOnly;
        let (id, material_two_sided) = match materials.get(&(material, shadows_only)) {
            Some(&entry) => entry,
            None => {
                let mut baked = bake_material(store.as_deref(), material.into());
                if shadows_only {
                    baked.albedo = Vec3::ZERO;
                    baked.emission = Vec3::ZERO;
                }
                let two_sided = baked.two_sided;
                let id = scene.add_material(baked).map_err(scene_error)?;
                materials.insert((material, shadows_only), (id, two_sided));
                (id, two_sided)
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
        let transform = Affine3A::from_scale_rotation_translation(
            transform.scale().to_glam(),
            transform.rotation().to_glam(),
            transform.position().to_glam(),
        );
        let shadow_two_sided = material_two_sided || shadow_mode == ShadowCastingMode::TwoSided;
        scene
            .add_mesh_with_shadow_sidedness(&positions, &indices, transform, id, shadow_two_sided)
            .map_err(scene_error)?;
    }
    let gathered = gather_lights(world);
    scene.lights = gathered.mixed;
    scene.baked_lights = gathered.baked;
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
            position: transform.position().to_glam(),
            rotation: transform.rotation().to_glam(),
        });
    }
    volumes.sort_by_key(|volume| volume.node);
    volumes
}

fn push_by_mode(lights: &mut GatheredLights, mode: LightBakeMode, light: BakeLight) {
    match mode {
        LightBakeMode::Realtime => {}
        LightBakeMode::Mixed => lights.mixed.push(light),
        LightBakeMode::Baked => lights.baked.push(light),
    }
}

/// The active `Mixed` and `Baked` lights, in the renderer's units.
pub(crate) fn gather_lights(world: &World) -> GatheredLights {
    let mut lights = GatheredLights::default();
    for (entity, light) in instances::<DirectionalLight3D, _>(world, Clone::clone) {
        if light.bake_mode() == LightBakeMode::Realtime {
            continue;
        }
        push_by_mode(
            &mut lights,
            light.bake_mode(),
            BakeLight::Directional {
                direction: global(world, entity).rotation().to_glam() * Vec3::Z,
                color: light_color(light.color(), light.use_color_temperature(), light.color_temperature()),
                illuminance: light.intensity(),
                angular_diameter: light.angular_diameter(),
            },
        );
    }
    for (entity, light) in instances::<PointLight3D, _>(world, Clone::clone) {
        if light.bake_mode() == LightBakeMode::Realtime {
            continue;
        }
        push_by_mode(
            &mut lights,
            light.bake_mode(),
            BakeLight::Point {
                position: global(world, entity).position().to_glam(),
                color: light_color(light.color(), light.use_color_temperature(), light.color_temperature()),
                intensity: luminous_intensity(light.intensity(), -1.0),
                range: light.range(),
                radius: light.source_radius(),
            },
        );
    }
    for (entity, light) in instances::<SpotLight3D, _>(world, Clone::clone) {
        if light.bake_mode() == LightBakeMode::Realtime {
            continue;
        }
        let transform = global(world, entity);
        let cos_outer = light.outer_angle().cos();
        push_by_mode(
            &mut lights,
            light.bake_mode(),
            BakeLight::Spot {
                position: transform.position().to_glam(),
                direction: transform.rotation().to_glam() * Vec3::Z,
                color: light_color(light.color(), light.use_color_temperature(), light.color_temperature()),
                intensity: luminous_intensity(light.intensity(), cos_outer),
                range: light.range(),
                cos_inner: light.inner_angle().cos(),
                cos_outer,
                radius: light.source_radius(),
            },
        );
    }
    for (entity, light) in instances::<RectLight, _>(world, Clone::clone) {
        if light.bake_mode() == LightBakeMode::Realtime {
            continue;
        }
        let transform = global(world, entity);
        push_by_mode(
            &mut lights,
            light.bake_mode(),
            BakeLight::Rect {
                center: transform.position().to_glam(),
                half_u: transform.rotation().to_glam() * Vec3::X * (light.size().x * 0.5),
                half_v: transform.rotation().to_glam() * Vec3::Y * (light.size().y * 0.5),
                color: light_color(light.color(), light.use_color_temperature(), light.color_temperature()),
                luminance: light.luminance(),
            },
        );
    }
    for (entity, light) in instances::<DiscLight, _>(world, Clone::clone) {
        if light.bake_mode() == LightBakeMode::Realtime {
            continue;
        }
        let transform = global(world, entity);
        push_by_mode(
            &mut lights,
            light.bake_mode(),
            BakeLight::Disc {
                center: transform.position().to_glam(),
                normal: transform.rotation().to_glam() * Vec3::Z,
                radius: light.radius(),
                color: light_color(light.color(), light.use_color_temperature(), light.color_temperature()),
                luminance: light.luminance(),
            },
        );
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
    let light = color.to_linear().to_glam().truncate();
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
