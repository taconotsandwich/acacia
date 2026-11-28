use acacia_app::App;
use acacia_ecs::World;
use acacia_render::RenderPipeline;
use acacia_render::config::PipelineConfig;

pub struct WorldViewStage {
    pub package: &'static str,
    pub order: u16,
    pub apply: fn(&mut App),
}

#[linkme::distributed_slice]
pub static WORLD_VIEW_APP_STAGES: [WorldViewStage];

#[linkme::distributed_slice]
pub static WORLD_VIEW_STAGES: [WorldViewStage];

pub fn apply_world_view_stages(app: &mut App, stages: &[WorldViewStage]) {
    let mut stages = stages.iter().collect::<Vec<_>>();
    stages.sort_by_key(|stage| (stage.order, stage.package));
    for stage in stages {
        (stage.apply)(app);
    }
}

/// What a package does to the World View's renderers when a project's
/// authored renderer applies: `prepare` reads the configuration before the
/// shared pipeline takes it, and `finish` applies what it prepared after.
pub struct WorldViewRendererStage {
    pub package: &'static str,
    pub prepare: fn(&World, &PipelineConfig) -> Result<Option<RenderPipeline>, String>,
    pub finish: fn(&mut World, &PipelineConfig, Option<RenderPipeline>),
}

#[linkme::distributed_slice]
pub static WORLD_VIEW_RENDERER_STAGES: [WorldViewRendererStage];
