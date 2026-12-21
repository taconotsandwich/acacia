use super::*;
use acacia_render::engine::NativeRenderFeature;
use acacia_render::feature::AcaciaRenderFeature;

#[test]
fn feature_id_is_stable() {
    let f = AcaciaShadowRenderFeature2D;
    assert_eq!(f.id(), "acacia::light2d::shadow");
}

#[test]
fn feature_produces_shadow_map_2d() {
    let f = AcaciaShadowRenderFeature2D;
    let produces = f.produces();
    assert_eq!(produces, vec![PipelineSlot::Color(SHADOW_MAP_2D_NAME.into())]);
}

#[test]
fn build_adds_shadow2d_compute_pass() {
    use acacia_ecs::world::World;
    use acacia_render::engine::RhiRenderGraph;

    let mut graph = RhiRenderGraph::new(1920, 1080);
    let world = World::new();

    acacia_render::engine::run_feature_passes(&AcaciaShadowRenderFeature2D, &mut graph, &world);

    assert!(graph.has_resource(SHADOW_MAP_2D_NAME));
    assert_eq!(graph.pass_count(), 1);
}

#[test]
fn shadow_angle_samples_is_256() {
    assert_eq!(SHADOW_ANGLE_SAMPLES, 256);
}

#[test]
fn shadow_light_slots_matches_soft_cap() {
    assert_eq!(SHADOW_LIGHT_SLOTS as usize, SHADOW_LIGHT_SOFT_CAP);
}
