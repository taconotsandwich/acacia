#[test]
fn editor_viewports_use_the_explicit_wgpu_rhi_context() {
    let editor_gpu = include_str!("../../../../acacia-editor-host/src/viewport_world/app.rs");
    let startup = include_str!("../../app/viewport_startup.rs");

    assert!(editor_gpu.contains("GpuDevice::new_with_backend_factory"));
    assert!(editor_gpu.contains("WgpuBackendFactory::new"));
    assert!(!editor_gpu.contains("require_wgpu_"));
    assert!(startup.contains("ViewportRenderer::new_with_gpu"));
    assert!(startup.contains("gpu_context.gpu().clone()"));
}

#[test]
fn viewport_and_asset_preview_compose_authoring_overlays_separately() {
    let viewport_contract = include_str!("../../../ui/panels/viewport_contract.slint");
    let asset_preview_contract = include_str!("../../../ui/panels/asset_preview_contract.slint");
    let viewport = include_str!("../../../ui/panels/viewport.slint");
    let asset_preview = include_str!("../../../ui/panels/asset_preview.slint");

    assert!(viewport_contract.contains("viewport-overlay-frame"));
    assert!(asset_preview_contract.contains("asset-preview-overlay-frame"));
    assert!(viewport.contains("source: ViewportContract.viewport-overlay-frame"));
    assert!(asset_preview.contains("source: AssetPreviewContract.asset-preview-overlay-frame"));
}
