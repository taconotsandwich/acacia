use acacia_app::App;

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
