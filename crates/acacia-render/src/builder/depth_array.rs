use acacia_rhi::{TextureDimension, TextureFormat};

use super::PassBuilder;
use crate::resource::{ResourceSizing, VirtualResourceId};

impl PassBuilder<'_> {
    /// Declare a square, multi-layer depth array attachment output.
    ///
    /// Creates an array texture of `layer_count` square layers, each
    /// `layer_resolution x layer_resolution`, and sets it as this pass's depth
    /// output. The physical texture is `D2` with `depth_or_array_layers =
    /// layer_count`; its default view is `D2Array`, which a multiview pass
    /// renders to across all layers at once. Pair with `set_multiview(layer_count)`.
    pub fn write_depth_array(
        &mut self,
        name: &str,
        format: TextureFormat,
        layer_resolution: u32,
        layer_count: u32,
    ) -> VirtualResourceId {
        let res_id = self.get_or_create_texture(
            name,
            format,
            ResourceSizing::Fixed {
                width: layer_resolution,
                height: layer_resolution,
            },
            TextureDimension::D2,
            layer_count,
        );
        self.graph.passes[self.pass_id.0 as usize].depth_output = Some(res_id);
        res_id
    }

    /// Declare a window into a (possibly shared) multi-layer depth array.
    ///
    /// Creates -- or reuses, if it already exists -- a square depth array of
    /// `total_layers` layers, each `layer_resolution x layer_resolution`, sets it
    /// as this pass's depth output, and configures the pass as a multiview pass
    /// over the contiguous window `[base_layer, base_layer + view_count)`.
    ///
    /// This is the windowed counterpart to `write_depth_array` + `set_multiview`:
    /// many passes can each target a disjoint window of one larger array, every
    /// pass staying within the adapter's `max_multiview_view_count`. The matching
    /// pipeline must be built with `multiview_mask = (1 << view_count) - 1`, and
    /// `@builtin(view_index)` (0-based within the pass) selects the layer, so the
    /// physical layer written is `base_layer + view_index`.
    ///
    /// The window starts cleared: the pass joins the array's writer chain,
    /// after its earlier writers, without loading what they drew. Their layers
    /// outside the window keep it.
    ///
    /// `base_layer + view_count` must not exceed `total_layers`.
    pub fn write_depth_array_window(
        &mut self,
        name: &str,
        format: TextureFormat,
        layer_resolution: u32,
        total_layers: u32,
        base_layer: u32,
        view_count: u32,
    ) -> VirtualResourceId {
        debug_assert!(
            base_layer + view_count <= total_layers,
            "multiview window [{base_layer}, {}) exceeds array layer count {total_layers}",
            base_layer + view_count
        );
        let res_id = self.claim_texture(
            name,
            format,
            ResourceSizing::Fixed {
                width: layer_resolution,
                height: layer_resolution,
            },
            TextureDimension::D2,
            total_layers,
        );
        self.graph.passes[self.pass_id.0 as usize].depth_output = Some(res_id);
        self.graph.passes[self.pass_id.0 as usize].clear_depth = true;
        self.set_multiview_window(base_layer, view_count);
        res_id
    }

    /// Declare one layer of a shared depth array as this pass's output.
    ///
    /// The layer starts cleared independently of the camera depth policy,
    /// unless this pass explicitly reads its prior depth. Depth reads preserve
    /// their contents even with a clear request. Other layers keep their contents.
    /// The pass uses
    /// a D2 attachment view
    /// and a single-view pipeline. `layer` must be below `total_layers`.
    pub fn write_depth_array_layer(
        &mut self,
        name: &str,
        format: TextureFormat,
        layer_resolution: u32,
        total_layers: u32,
        layer: u32,
    ) -> VirtualResourceId {
        assert!(layer < total_layers, "depth array layer exceeds its layer count");
        let res_id = self.claim_texture(
            name,
            format,
            ResourceSizing::Fixed {
                width: layer_resolution,
                height: layer_resolution,
            },
            TextureDimension::D2,
            total_layers,
        );
        let pass = &mut self.graph.passes[self.pass_id.0 as usize];
        pass.depth_output = Some(res_id);
        pass.depth_layer = Some(layer);
        pass.clear_depth |= !pass.reads.contains(&res_id);
        res_id
    }
}
