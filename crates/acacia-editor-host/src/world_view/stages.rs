use acacia_app::App;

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
