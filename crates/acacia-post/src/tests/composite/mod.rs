use super::*;

#[test]
fn composite_feature_requires_ldr_and_produces_frame_target() {
    let feature = CompositeFeature;
    assert!(
        feature
            .requires()
            .contains(&PipelineSlot::Color("ldr".into()))
    );
    assert!(feature.produces().contains(&PipelineSlot::Color(
        acacia_render::FRAME_TARGET_GRAPH_OUTPUT.into()
    )));
}

#[test]
fn composite_output_rect_stays_native_when_render_extent_is_scaled() {
    let mut graph = RenderGraph::new(1920, 1080);
    graph.set_viewport_rect(0, 0, 960, 540);
    graph.set_native_output_rect(0, 0, 1920, 1080);

    assert_eq!(composite_output_rect(&graph), (0, 0, 1920, 1080));
}
