use acacia_core::engine::ToGlam;
use std::collections::HashMap;
use std::path::Path;

use acacia_core::ShadowCastingMode;
use acacia_ecs::{Entity, World};
use acacia_light3d::{LightingBakeProfile, LightmapData, ProbeVolumeSample};
use acacia_render3d::{GlobalIllumination, MeshFilter, MeshRenderer};
use glam::{Affine3A, Vec3};
use uuid::Uuid;

use super::{BakedLightmap, SceneBakeError, gather, lightmap_raster, probe_sample};
use crate::{BakeControl, BakeScene, BakeSettings, CpuBackend, bake_probes};

pub(super) fn bake(
    world: &World,
    nodes: &HashMap<Entity, Uuid>,
    scene_path: &Path,
    scene: &BakeScene,
    profile: &LightingBakeProfile,
    control: &BakeControl,
) -> Result<Vec<BakedLightmap>, SceneBakeError> {
    control.checkpoint()?;
    let mut targets = gather::instances::<MeshRenderer, _>(world, Clone::clone);
    targets.retain(|(_, renderer)| {
        renderer.global_illumination() == GlobalIllumination::Lightmap
            && renderer.shadow_casting_mode() != ShadowCastingMode::ShadowsOnly
    });
    targets.sort_by_key(|(entity, _)| nodes.get(entity).copied());
    let mut static_scene = scene.clone();
    static_scene.environment = Vec3::ZERO;
    let backend = CpuBackend::new(&static_scene);
    let settings = BakeSettings {
        samples: profile.samples,
        bounces: profile.bounces,
        seed: profile.seed,
        threads: 0,
    };
    let mut baked = Vec::new();
    for (entity, renderer) in targets {
        control.checkpoint()?;
        let Some(&node) = nodes.get(&entity) else {
            continue;
        };
        let error = |reason: &str| SceneBakeError::SceneLoad(format!("lightmap node {node}: {reason}"));
        if !renderer.lightmap_scale().is_finite() || renderer.lightmap_scale() <= 0.0 {
            return Err(error("LightmapScale must be finite and positive"));
        }
        let filter = world
            .get_component::<MeshFilter>(entity)
            .ok_or_else(|| error("requires a mesh"))?;
        let mesh = acacia_render3d::engine::mesh_filter_handle(&filter)
            .get()
            .ok_or_else(|| error("requires an imported mesh"))?;
        let transform = gather::global(world, entity);
        let transform = Affine3A::from_scale_rotation_translation(
            transform.scale().to_glam(),
            transform.rotation().to_glam(),
            transform.position().to_glam(),
        );
        let side = lightmap_raster::resolution(
            &mesh,
            transform,
            profile.lightmap_texels_per_unit as f32 * renderer.lightmap_scale(),
            profile.lightmap_max_size,
        )
        .map_err(error)?;
        let surface = lightmap_raster::rasterize(&mesh, transform, side).map_err(error)?;
        let positions: Vec<Vec3> = surface
            .iter()
            .flatten()
            .map(|surface| surface.position + surface.normal * (surface.position.abs().max_element() * 1e-5).max(1e-4))
            .collect();
        let irradiance = bake_probes(
            &static_scene,
            &backend,
            &positions,
            &settings,
            &control.phase("Lightmaps"),
        )?;
        let mut irradiance = irradiance.iter();
        let mut samples: Vec<ProbeVolumeSample> = surface
            .iter()
            .map(|surface| {
                if surface.is_some() {
                    probe_sample(irradiance.next().unwrap(), 1.0)
                } else {
                    ProbeVolumeSample::default()
                }
            })
            .collect();
        if profile.denoise_lightmaps {
            super::lightmap_denoise::denoise([side, side], &surface, &mut samples);
        }
        control.checkpoint()?;
        let data = acacia_light3d::engine::lightmap_data_from_samples([side, side], &samples).map_err(error)?;
        baked.push(BakedLightmap {
            node,
            path: LightmapData::baked_path(scene_path, node),
            data,
        });
    }
    Ok(baked)
}

#[cfg(test)]
#[path = "../tests/scene_bake/lightmaps.rs"]
mod tests;
