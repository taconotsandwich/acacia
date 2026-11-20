use super::*;
use crate::camera::CurrentRenderCameraOutput;
use crate::pass::PassKind;
use crate::resource::{VirtualResourceDesc, VirtualResourceId};
use crate::{FrameTarget, RenderTargetSettings};
use acacia_gpu::{TextureFormat, TextureHandle, TextureStore};

#[derive(Clone)]
pub struct PipelineWarmPass {
    pub name: String,
    pub kind: PassKind,
    pub reads: Vec<String>,
    pub colors: Vec<(TextureFormat, u32)>,
    pub depth: Option<(TextureFormat, u32)>,
}

#[derive(Clone)]
pub struct CurrentPipelineWarmTarget {
    pub format: TextureFormat,
    pub sample_count: u32,
    pub passes: Vec<PipelineWarmPass>,
}
impl Resource for CurrentPipelineWarmTarget {}

impl CurrentPipelineWarmTarget {
    pub fn pass(&self, name: &str) -> Option<&PipelineWarmPass> {
        self.passes.iter().find(|pass| pass.name == name)
    }
    pub fn reads(&self, resource: &str) -> bool {
        self.passes
            .iter()
            .any(|pass| pass.reads.iter().any(|name| name == resource))
    }
}

fn attachment(
    graph: &RenderGraph,
    id: VirtualResourceId,
    world: &World,
) -> Option<(TextureFormat, u32)> {
    match &graph.resources[id.0 as usize].desc {
        VirtualResourceDesc::Texture { format, .. } => Some((
            *format,
            if crate::allocator::sample_resolve(graph, id).is_some() {
                graph.sample_count()
            } else {
                1
            },
        )),
        VirtualResourceDesc::ImportedTexture { handle } => {
            world.get_resource::<TextureStore>().and_then(|textures| {
                textures
                    .texture(*handle)
                    .ok()
                    .map(|texture| (texture.format(), texture.sample_count()))
            })
        }
        _ => None,
    }
}

pub(crate) type WarmPlans = Vec<(
    std::sync::Arc<dyn crate::feature::RenderFeature>,
    Option<VirtualResourceId>,
    std::ops::Range<usize>,
)>;

impl RenderPipeline {
    pub fn warm(&self, world: &mut World) -> Result<(), String> {
        crate::depth_resolve::prepare_depth_resolve_gpu(world);
        let history = world.remove_resource::<crate::CurrentViewHistory>();
        let result = self.warm_plan(world);
        if let Some(history) = history {
            world.insert_resource(history);
        }
        result
    }

    fn warm_plan(&self, world: &mut World) -> Result<(), String> {
        let settings = world
            .get_resource::<RenderTargetSettings>()
            .map(|value| *value)
            .unwrap_or_default();
        let (width, height) = world
            .get_resource::<FrameTarget>()
            .map(|target| settings.scaled_extent(target.width.max(1), target.height.max(1)))
            .unwrap_or((1, 1));
        let mut graph = RenderGraph::new(width, height);
        graph.set_sample_count(settings.sample_count());
        let (name, texture) = world
            .get_resource::<FrameTarget>()
            .map(|target| (target.output_resource().to_owned(), target.texture))
            .unwrap_or_else(|| {
                (
                    crate::FRAME_TARGET_GRAPH_OUTPUT.to_owned(),
                    TextureHandle::PLACEHOLDER,
                )
            });
        graph.import_texture(&name, texture);
        graph.set_output(&name);
        let capture = world
            .get_resource::<CurrentRenderCameraOutput>()
            .is_some_and(|output| output.capture);
        let mut plans = Vec::new();
        self.build_output_graph_observed(
            &mut graph,
            world,
            true,
            capture,
            |entry, scene, passes| {
                plans.push((entry.feature.clone(), scene, passes));
            },
        );
        self.warm_built(world, &graph, plans)
    }

    pub(crate) fn warm_built(
        &self,
        world: &mut World,
        graph: &RenderGraph,
        plans: WarmPlans,
    ) -> Result<(), String> {
        let settings = world
            .get_resource::<RenderTargetSettings>()
            .map(|value| *value)
            .unwrap_or_default();
        let compiled = graph.compile().map_err(|error| error.to_string())?;
        if let (Some(gpu), Some(resolve)) = (
            world.get_resource::<acacia_gpu::GpuDevice>(),
            world.get_resource::<crate::depth_resolve::DepthResolveGpu>(),
        ) {
            resolve
                .warm(&gpu, graph, &compiled.pass_order)
                .map_err(|error| error.to_string())?;
        }

        let previous = world.remove_resource::<CurrentPipelineWarmTarget>();
        let result = (|| {
            for (feature, scene, range) in plans {
                let passes: Vec<_> = range
                    .filter(|index| {
                        compiled
                            .live_passes
                            .contains(&crate::pass::PassId(*index as u32))
                    })
                    .map(|index| {
                        let pass = &graph.passes[index];
                        PipelineWarmPass {
                            name: pass.name.clone(),
                            kind: pass.kind,
                            reads: pass
                                .reads
                                .iter()
                                .map(|id| graph.resources[id.0 as usize].name.clone())
                                .collect(),
                            colors: pass
                                .color_outputs
                                .iter()
                                .filter_map(|id| attachment(graph, *id, world))
                                .collect(),
                            depth: pass
                                .depth_output
                                .and_then(|id| attachment(graph, id, world)),
                        }
                    })
                    .collect();
                if passes.is_empty() {
                    continue;
                }
                let (format, sample_count) = scene
                    .and_then(|id| attachment(graph, id, world))
                    .unwrap_or((settings.hdr_format, settings.sample_count()));
                world.insert_resource(CurrentPipelineWarmTarget {
                    format,
                    sample_count,
                    passes,
                });
                feature.warm(world, self.path.unwrap_or_default())?;
            }
            Ok(())
        })();
        world.remove_resource::<CurrentPipelineWarmTarget>();
        if let Some(previous) = previous {
            world.insert_resource(previous);
        }
        result
    }
}
