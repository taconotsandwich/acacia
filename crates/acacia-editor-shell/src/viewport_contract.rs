use acacia_editor::viewport::ViewportPresentationSurface;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewportViewMode {
    D3,
    D2,
}

#[derive(Clone)]
pub struct ViewportPresentation {
    pub surface: ViewportPresentationSurface,
    pub image: slint::Image,
    pub overlay: slint::Image,
}

impl ViewportViewMode {
    pub fn from_index(index: i32) -> Option<Self> {
        match index {
            0 => Some(Self::D3),
            1 => Some(Self::D2),
            _ => None,
        }
    }

    pub fn index(self) -> i32 {
        match self {
            Self::D3 => 0,
            Self::D2 => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TransformValues {
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ViewportDebugStats {
    pub cameras_2d: usize,
    pub global_transforms_2d: usize,
    pub sprite_renderers: usize,
    pub sprite_catalog_hits: usize,
    pub sprite_loaded: usize,
    pub collected_sprites: usize,
    pub prepared_sprites: usize,
    pub prepared_atlases: usize,
    pub prepared_placeholder_atlases: usize,
    pub prepared_viewable_atlases: usize,
    pub prepared_alpha_max: u8,
    pub first_sprite_x: f32,
    pub first_sprite_y: f32,
    pub tilemaps: usize,
    pub tile_catalog_hits: usize,
    pub tile_loaded: usize,
    pub asset_preload_sprites: usize,
    pub asset_preload_anim_clips: usize,
    pub asset_preload_tilesets: usize,
    pub asset_preload_tile_data: usize,
    pub asset_loading: usize,
    pub asset_failed: usize,
    pub asset_missing: usize,
    pub prepared_tilemaps: usize,
    pub prepared_tile_cells: usize,
    pub prepared_nonzero_tiles: usize,
    pub prepared_tile_atlases: usize,
    pub prepared_tile_viewable_atlases: usize,
    pub sprite_render_resources: bool,
    pub sprite_view_buffer: bool,
    pub sprite_prepared_frame: bool,
    pub sprite_instance_buffer: bool,
    pub tilemap_render_resources: bool,
    pub fullscreen_pipeline: bool,
    pub readback_pending: bool,
    pub completed_readbacks: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ImportedAssetRefresh {
    pub(crate) meshes: usize,
    pub(crate) materials: usize,
}

#[cfg(feature = "editor-package-acacia-rendering3d")]
#[cfg_attr(test, allow(unused_imports))]
pub use crate::viewport::ViewportRenderer;
#[cfg(feature = "editor-package-acacia-rendering3d")]
#[cfg_attr(test, allow(unused_imports))]
pub use acacia_gizmos::GizmoTool;

#[cfg(not(feature = "editor-package-acacia-rendering3d"))]
#[cfg_attr(test, allow(unused_imports))]
pub use crate::viewport_base::{GizmoTool, ViewportRenderer};
