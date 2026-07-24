#[test]
fn live_surface_timer_forwards_gpu_images_without_cpu_pixel_buffers() {
    let timer = include_str!("../render_timer.rs");
    let surfaces = include_str!("../render_coordinator/surfaces.rs");

    assert!(!timer.contains("SharedPixelBuffer"));
    assert!(!surfaces.contains("poll_pending_frame"));
    assert!(!surfaces.contains("has_pending_readback"));
    assert!(surfaces.contains("renderer.render_presented()"));
    assert!(surfaces.contains("renderer.render_runtime_presented()"));
}

#[test]
fn editor_viewports_use_the_explicit_wgpu_rhi_context() {
    let editor_gpu = include_str!("../../viewport_world/app.rs");
    let startup = include_str!("../viewport_startup.rs");

    assert!(editor_gpu.contains("GpuDevice::new_with_backend_factory"));
    assert!(editor_gpu.contains("WgpuBackendFactory::new"));
    assert!(!editor_gpu.contains("require_wgpu_"));
    assert!(startup.contains("ViewportRenderer::new_with_gpu"));
    assert!(startup.contains("gpu_context.gpu().clone()"));
}

#[test]
fn viewport_and_asset_preview_compose_authoring_overlays_separately() {
    let bridge = super::bridge_ui_source();
    let viewport = include_str!("../../../ui/panels/viewport.slint");
    let asset_preview = include_str!("../../../ui/panels/asset_preview.slint");

    assert!(bridge.contains("viewport-overlay-frame"));
    assert!(bridge.contains("asset-preview-overlay-frame"));
    assert!(viewport.contains("source: EditorBridge.viewport-overlay-frame"));
    assert!(asset_preview.contains("source: EditorBridge.asset-preview-overlay-frame"));
}
