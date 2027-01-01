use crate::draw::DrawShader;
use crate::material::{MaterialPassInfo, MaterialPassMask, MaterialStore};
use crate::pbr::{PbrPass, PbrPipelineRes, PbrVariantKey};
use crate::project_material::{AuthoredMaterialGpuStore, AuthoredMaterialStore};
use acacia_core::{AlphaMode, Entity, MaterialPipelineKind};
use acacia_ecs::{IncludeInactive, IntoSystem, Resource, System, World};
use acacia_gpu::GpuDevice;
use acacia_render::feature::RenderingPath;
use acacia_render3d::{
    BillboardRenderer, InstancedMeshRenderer, MaterialId, MeshFilter, MeshRenderer, StaticInstanceBatches,
};
use std::time::Duration;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;
#[cfg(target_arch = "wasm32")]
use web_time::Instant;

/// Error warming scene render pipelines ahead of the first frame.
#[derive(Debug, thiserror::Error)]
pub enum SceneWarmupError {
    #[error("{0}")]
    Environment(#[from] acacia_render3d::EnvironmentPrepareError),
    #[error("{0}")]
    Pipeline(#[from] acacia_render::PipelineWarmupError),
}

#[derive(Clone, Copy, Default)]
pub struct ScenePipelineWarmup {
    pub elapsed: Duration,
    pub pipelines_created: u64,
}
impl Resource for ScenePipelineWarmup {}

#[derive(Clone, Copy)]
pub(crate) enum WarmPass {
    Builtin { transparent: bool },
    Pbr(PbrPass),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Usage {
    pub material: MaterialId,
    pub crossfade: bool,
}

fn usages(world: &World) -> Vec<Usage> {
    let mut uses = Vec::new();
    world.query_each::<(Entity, &MeshRenderer, Option<&MeshFilter>), IncludeInactive, ()>(
        |(_, (_, renderer, filter))| {
            let crossfade = filter.is_some_and(|filter| {
                let handle = acacia_render3d::engine::mesh_filter_handle(filter);
                let mesh = handle.get().or_else(|| {
                    world
                        .get_resource::<acacia_loader::AssetServer>()
                        .and_then(|server| server.get_handle::<acacia_mesh::Mesh>(handle.id()))
                        .and_then(|handle| handle.get())
                });
                !acacia_render3d::engine::mesh_filter_lod_meshes(filter).is_empty()
                    || mesh.is_some_and(|mesh| !acacia_mesh::engine::lods(&mesh).is_empty())
            });
            uses.push(Usage {
                material: renderer.material().into(),
                crossfade,
            });
        },
    );
    world.query_each::<&BillboardRenderer, IncludeInactive, ()>(|(_, renderer)| {
        uses.push(Usage {
            material: renderer.material().into(),
            crossfade: false,
        });
    });
    world.query_each::<&InstancedMeshRenderer, IncludeInactive, ()>(|(_, renderer)| {
        uses.push(Usage {
            material: renderer.material().into(),
            crossfade: false,
        });
    });
    if let Some(batches) = world.get_resource::<StaticInstanceBatches>() {
        uses.extend(batches.batches().map(|batch| Usage {
            material: batch.material,
            crossfade: false,
        }));
    }
    // A material set may be loaded before its entities are instantiated;
    // warm-up adds the loaded authored instances to their store first.
    let mut loaded = Vec::new();
    if let Some(store) = world.get_resource::<MaterialStore>() {
        loaded.extend(store.iter().map(|(id, _)| id));
    }
    if let Some(store) = world.get_resource::<AuthoredMaterialStore>() {
        loaded.extend(store.iter().map(|(id, _)| id));
    }
    for id in loaded {
        if !uses.iter().any(|usage| usage.material == id) {
            uses.push(Usage {
                material: id,
                crossfade: false,
            });
        }
    }
    uses
}

/// A used or loaded material, routed the way draw preparation routes it.
pub(crate) struct WarmMaterial {
    pub usage: Usage,
    pub info: MaterialPassInfo,
    pub double_sided: bool,
    pub shader: DrawShader,
}

/// The materials the scene's draws will use. An authored surface requests its
/// prepared program; explicit authored passes build their pipelines when they
/// are prepared, so they are not listed.
pub(crate) fn materials(world: &World) -> Vec<WarmMaterial> {
    let store = world.get_resource::<MaterialStore>();
    let authored = world.get_resource::<AuthoredMaterialGpuStore>();
    usages(world)
        .into_iter()
        .filter_map(|usage| {
            if let Some(material) = authored.as_ref().and_then(|store| store.get(usage.material)) {
                let surface = material.surface?;
                return Some(WarmMaterial {
                    usage,
                    info: surface.info,
                    double_sided: surface.double_sided,
                    shader: surface.shader,
                });
            }
            let material = store.as_ref()?.material(usage.material)?;
            Some(WarmMaterial {
                usage,
                info: material.pass_info(),
                double_sided: material.double_sided(),
                shader: DrawShader::Builtin,
            })
        })
        .collect()
}

pub(crate) fn crossfade_flags(usage: Usage) -> &'static [bool] {
    if usage.crossfade { &[false, true] } else { &[false] }
}

pub(crate) fn warm_pass(
    world: &World,
    pass: WarmPass,
    path: RenderingPath,
) -> Result<(), acacia_render::PipelineWarmupError> {
    for WarmMaterial {
        usage,
        info,
        double_sided,
        shader,
    } in materials(world)
    {
        let blended = matches!(info.alpha_mode, AlphaMode::Blend);
        let crossfades = crossfade_flags(usage).iter().copied();
        match pass {
            WarmPass::Pbr(pass) if info.pipeline == MaterialPipelineKind::Pbr => {
                let selected = match pass {
                    PbrPass::GBuffer => {
                        path == RenderingPath::Deferred && info.passes.contains(MaterialPassMask::GBUFFER)
                    }
                    PbrPass::ForwardOpaque => {
                        info.passes.contains(MaterialPassMask::FORWARD_PBR)
                            || path != RenderingPath::Deferred && info.passes.contains(MaterialPassMask::GBUFFER)
                    }
                    PbrPass::ForwardTransmissive => info.passes.contains(MaterialPassMask::FORWARD_TRANSMISSIVE),
                    PbrPass::Transparent => blended,
                    PbrPass::DepthNormal => !blended,
                };
                if !selected {
                    continue;
                }
                if let Some(pipelines) = world.get_resource::<PbrPipelineRes>() {
                    let cookies_active = crate::light_cookies::has_any_cookie_light(world);
                    for crossfade in crossfades {
                        let key = PbrVariantKey {
                            pass,
                            crossfade,
                            double_sided,
                        };
                        pipelines.lookup(&shader, key)?;
                        if cookies_active {
                            pipelines.lookup_for(&shader, key, true)?;
                        }
                    }
                }
            }
            WarmPass::Builtin { transparent } if transparent == blended => {
                for crossfade in crossfades {
                    match info.pipeline {
                        MaterialPipelineKind::Unlit => {
                            if let Some(pipelines) = world.get_resource::<crate::UnlitPipelineRes>() {
                                pipelines.family(&shader)?.pipeline_for(info.alpha_mode, double_sided)?;
                            }
                        }
                        MaterialPipelineKind::Lit => {
                            if let Some(pipelines) = world.get_resource::<crate::LitPipelineRes>() {
                                pipelines.pipeline_for_with_crossfade(info.alpha_mode, crossfade)?;
                            }
                        }
                        MaterialPipelineKind::Stylized => {
                            if let Some(pipelines) = world.get_resource::<crate::StylizedPipelineRes>() {
                                pipelines.pipeline_for_with_crossfade(info.alpha_mode, crossfade)?;
                            }
                        }
                        MaterialPipelineKind::Pbr => {}
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

pub fn warm_scene(world: &mut World) -> Result<(), SceneWarmupError> {
    if world.get_resource::<GpuDevice>().is_none() {
        return Ok(());
    }
    let start = Instant::now();
    let before = world.resource::<GpuDevice>().pipeline_cache().statistics();
    let mut synchronize = crate::systems::sync_referenced_material_assets.into_system();
    synchronize.initialize(world);
    synchronize.run(world);
    synchronize.flush_commands(world);
    let mut loaded = crate::systems::sync_loaded_authored_materials.into_system();
    loaded.initialize(world);
    loaded.run(world);
    loaded.flush_commands(world);
    let cache = world.resource::<GpuDevice>().pipeline_cache();
    cache.warmup(|| -> Result<(), SceneWarmupError> {
        let environment = world
            .get_resource::<acacia_render3d::EnvironmentPasses>()
            .map(|passes| passes.0.clone());
        if let Some(environment) = environment {
            environment.prepare_frame(world)?;
        }
        crate::skybox_load::load_skybox_cubemap(world);
        crate::retarget::retarget_material_pipelines(world);
        crate::project_material::prepare_authored_material_gpu(world);
        crate::opaque_batches::compact::warm_opaque_compaction_pipeline(world)?;
        warm_loaded(world)?;
        Ok(())
    })?;
    let after = world.resource::<GpuDevice>().pipeline_cache().statistics();
    world.insert_resource(ScenePipelineWarmup {
        elapsed: start.elapsed(),
        pipelines_created: after.render_builds + after.compute_builds - before.render_builds - before.compute_builds,
    });
    Ok(())
}

fn warm_loaded(world: &mut World) -> Result<(), acacia_render::PipelineWarmupError> {
    for output in crate::systems::warm_outputs(world) {
        acacia_render::driver::warm_output_pipeline(world, &output)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/warmup/mod.rs"]
mod tests;
