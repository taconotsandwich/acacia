use acacia_app::App;
use acacia_ecs::World;
use acacia_render::AcaciaRenderPipeline;
use acacia_render::config::AcaciaRendererConfig;

pub struct WorldViewStage {
    pub package: &'static str,
    pub order: u16,
    pub apply: fn(&mut App),
}
pub struct WorldViewAppStage(pub WorldViewStage);

pub fn apply_world_view_stages<'a>(app: &mut App, stages: impl IntoIterator<Item = &'a WorldViewStage>) {
    let mut stages = stages.into_iter().collect::<Vec<_>>();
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
    pub prepare: fn(&World, &AcaciaRendererConfig) -> Result<Option<AcaciaRenderPipeline>, super::WorldViewError>,
    pub finish: fn(&mut World, &AcaciaRendererConfig, Option<AcaciaRenderPipeline>),
}
