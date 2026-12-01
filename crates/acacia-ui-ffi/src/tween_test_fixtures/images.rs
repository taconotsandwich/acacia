use acacia_ecs::World;

pub fn image_metrics(world: &mut World, size: [f32; 2]) {
    let images = std::collections::HashMap::from([(
        acacia_ui_paint::UiImageSource::Asset("test/tween-wide".into()),
        acacia_ui_paint::ResolvedUiImage {
            uv_min: [0., 0.],
            uv_max: [1., 1.],
            size_px: size,
        },
    )]);
    let mut metrics = acacia_ui_paint::UiImageMetrics::default();
    metrics.replace_resolved(&images);
    world.insert_resource(metrics);
}
