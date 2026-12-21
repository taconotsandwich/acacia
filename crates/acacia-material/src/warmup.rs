use crate::material::{AlphaMode, MaterialPassMask, MaterialStore};
use crate::pbr::{PbrPass, PbrPipelineRes, PbrVariantKey};
use acacia_core::{Entity, MaterialPipelineKind};
use acacia_ecs::{IncludeInactive, IntoSystem, Resource, System, World};
use acacia_gpu::GpuDevice;
use acacia_render::feature::RenderingPath;
use acacia_render3d::{BillboardRenderer, MaterialId, MeshFilter, MeshRenderer, StaticInstanceBatches};
use std::time::Duration;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;
#[cfg(target_arch = "wasm32")]
use web_time::Instant;

/// Error warming scene render pipelines ahead of the first frame.
#[derive(Debug)]
pub enum SceneWarmupError {
    Environment(acacia_render3d::EnvironmentPrepareError),
    Pipeline(acacia_render::PipelineWarmupError),
}

impl std::fmt::Display for SceneWarmupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Environment(error) => error.fmt(f),
            Self::Pipeline(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for SceneWarmupError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Environment(error) => Some(error),
            Self::Pipeline(error) => Some(error),
        }
    }
}

impl From<acacia_render3d::EnvironmentPrepareError> for SceneWarmupError {
    fn from(error: acacia_render3d::EnvironmentPrepareError) -> Self {
        Self::Environment(error)
    }
}

impl From<acacia_render::PipelineWarmupError> for SceneWarmupError {
    fn from(error: acacia_render::PipelineWarmupError) -> Self {
        Self::Pipeline(error)
    }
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

pub(crate) fn usages(world: &World, store: &MaterialStore) -> Vec<Usage> {
    let mut uses = Vec::new();
    world.query_each::<(Entity, &MeshRenderer, Option<&MeshFilter>), IncludeInactive, ()>(
        |(_, (_, renderer, filter))| {
            let crossfade = filter.is_some_and(|filter| {
                let mesh = filter.mesh().get().or_else(|| {
                    world
                        .get_resource::<acacia_loader::AssetServer>()
                        .and_then(|server| server.get_handle::<acacia_mesh::Mesh>(filter.mesh().id()))
                        .and_then(|handle| handle.get())
                });
                !filter.lod_meshes().is_empty() || mesh.is_some_and(|mesh| !acacia_mesh::engine::lods(&mesh).is_empty())
            });
            uses.push(Usage {
                material: renderer.material(),
                crossfade,
            });
        },
    );
    world.query_each::<&BillboardRenderer, IncludeInactive, ()>(|(_, renderer)| {
        uses.push(Usage {
            material: renderer.material(),
            crossfade: false,
        });
    });
    if let Some(batches) = world.get_resource::<StaticInstanceBatches>() {
        uses.extend(batches.batches().map(|batch| Usage {
            material: batch.material,
            crossfade: false,
        }));
    }
    // A material set may be loaded before its entities are instantiated.
    for (id, _) in store.iter() {
        if !uses.iter().any(|usage| usage.material == id) {
            uses.push(Usage {
                material: id,
                crossfade: false,
            });
        }
    }
    uses
}

pub(crate) fn crossfade_flags(usage: Usage) -> &'static [bool] {
    if usage.crossfade { &[false, true] } else { &[false] }
}

pub(crate) fn warm_pass(
    world: &World,
    pass: WarmPass,
    path: RenderingPath,
) -> Result<(), acacia_render::PipelineWarmupError> {
    let Some(store) = world.get_resource::<MaterialStore>() else {
        return Ok(());
    };
    for usage in usages(world, &store) {
        let Some(material) = store.material(usage.material) else {
            continue;
        };
        let info = material.pass_info();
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
                    for crossfade in crossfades {
                        pipelines.lookup(PbrVariantKey {
                            pass,
                            crossfade,
                            double_sided: material.double_sided(),
                        })?;
                    }
                }
            }
            WarmPass::Builtin { transparent } if transparent == blended => {
                for crossfade in crossfades {
                    match info.pipeline {
                        MaterialPipelineKind::Unlit => {
                            if let Some(pipelines) = world.get_resource::<crate::UnlitPipelineRes>() {
                                pipelines.pipeline_for(info.alpha_mode, material.double_sided())?;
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
    #[cfg(feature = "profiler-tracy")]
    let _span = acacia_profiler::tracy::scope("scene pipeline warm-up");
    let start = Instant::now();
    let before = world.resource::<GpuDevice>().pipeline_cache().statistics();
    let mut synchronize = crate::systems::sync_referenced_material_assets.into_system();
    synchronize.initialize(world);
    synchronize.run(world);
    synchronize.flush_commands(world);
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
