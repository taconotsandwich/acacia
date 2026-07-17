#[test]
fn live_surface_timer_forwards_gpu_images_without_cpu_pixel_buffers() {
    let timer = include_str!("../render_timer.rs");
    let surfaces = include_str!("../render_timer_surfaces.rs");

    assert!(!timer.contains("SharedPixelBuffer"));
    assert!(!surfaces.contains("poll_pending_frame"));
    assert!(!surfaces.contains("has_pending_readback"));
    assert!(surfaces.contains("renderer.render_presented()"));
    assert!(surfaces.contains("renderer.render_runtime_presented()"));
}

#[test]
fn slint_and_viewport_renderers_share_the_manual_wgpu_context() {
    let gpu_context = include_str!("../gpu_context.rs");
    let startup = include_str!("../viewport_startup.rs");

    assert!(gpu_context.contains("require_wgpu_28"));
    assert!(gpu_context.contains("WGPUConfiguration::Manual"));
    assert!(startup.contains("ViewportRenderer::new_with_gpu"));
    assert!(startup.contains("gpu_context.gpu().clone()"));
}

#[test]
fn viewport_and_asset_preview_compose_authoring_overlays_separately() {
    let bridge = include_str!("../../../ui/bridge.slint");
    let viewport = include_str!("../../../ui/panels/viewport.slint");
    let asset_preview = include_str!("../../../ui/panels/asset_preview.slint");

    assert!(bridge.contains("viewport-overlay-frame"));
    assert!(bridge.contains("asset-preview-overlay-frame"));
    assert!(viewport.contains("source: EditorBridge.viewport-overlay-frame"));
    assert!(asset_preview.contains("source: EditorBridge.asset-preview-overlay-frame"));
}
