//! The scissor a layer is composited under when its boundary clip is cut into
//! the stencil: that clip, carried through the projection the layer is
//! composited with, onto the target's pixels.

use super::*;

/// A canvas 128 units square, so every corner below lands on a pixel exactly.
fn canvas() -> [f32; 16] {
    orthographic_2d(128.0, 128.0)
}

#[test]
fn a_clip_is_scissored_to_the_pixels_its_projection_covers() {
    assert_eq!(
        projected_clip_scissor([16.0, 32.0, 48.0, 64.0], &canvas(), (128, 128), [0, 0, 128, 128]),
        Some([16, 32, 48, 64])
    );
    assert_eq!(
        projected_clip_scissor([16.0, 32.0, 48.0, 64.0], &canvas(), (256, 256), [0, 0, 256, 256]),
        Some([32, 64, 96, 128]),
        "a target with twice the pixels doubles every edge"
    );
}

#[test]
fn a_clip_is_cut_to_the_viewport_and_one_with_no_area_has_no_scissor() {
    assert_eq!(
        projected_clip_scissor([96.0, 64.0, 64.0, 128.0], &canvas(), (128, 128), [0, 0, 128, 128]),
        Some([96, 64, 32, 64]),
        "the part past the viewport's far edges is cut away"
    );
    assert_eq!(
        projected_clip_scissor([16.0, 32.0, 0.0, 64.0], &canvas(), (128, 128), [0, 0, 128, 128]),
        None
    );
}

#[test]
fn ui_layer_handles_round_trip_through_from_map_get_and_into_iter() {
    let mut graph = RhiRenderGraph::new(16, 16);
    let result = graph.import_texture("result", acacia_gpu::GpuTextureId::PLACEHOLDER);
    let backdrop = graph.import_texture("backdrop", acacia_gpu::GpuTextureId::PLACEHOLDER);
    let mut tree = crate::UILayerTree::new();
    let layer = tree.open(UILayerId::ROOT, 0, 0.0);

    let handles = UILayerHandles::from_map(HashMap::from([(layer, (result, Some(backdrop)))]));
    assert_eq!(handles.get(layer), Some((result, Some(backdrop))));
    assert_eq!(handles.get(UILayerId::ROOT), None);

    let collected: HashMap<_, _> = handles.into_iter().collect();
    assert_eq!(collected.len(), 1);
    assert_eq!(collected.get(&layer).copied(), Some((result, Some(backdrop))));
}
