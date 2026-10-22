#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewportViewMode {
    D3,
    D2,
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

/// The authoring overlay drawn over an editor frame: premultiplied RGBA8 at
/// the frame's size. A renderer paints it again only when what it draws
/// changes, under a new `revision`; frames that repeat it share the pixels.
#[derive(Clone, Debug)]
pub struct AuthoringOverlay {
    pub revision: u64,
    pub pixels: std::sync::Arc<Vec<u8>>,
}

/// A world-space segment a gizmo drawer paints over the viewport.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GizmoLine {
    pub from: [f32; 3],
    pub to: [f32; 3],
    pub rgba: [u8; 4],
}

/// A world-space point a gizmo drawer marks over the viewport at a fixed
/// screen size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GizmoPoint {
    pub position: [f32; 3],
    pub rgba: [u8; 4],
}

/// The view the active editor tool draws for: the world view-projection,
/// column-major, and the panel's size in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolView {
    pub view_projection: [f32; 16],
    pub size: [f32; 2],
}

/// A shape the active editor tool draws for one frame, in world space, with
/// straight RGBA colours in 0..1. Overlay shapes draw over the frame; the
/// others and meshes are depth-tested against the 3D world. Screen shapes
/// keep their size, `pixels` logical pixels across, at any distance.
#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ToolShape {
    Line {
        from: [f32; 3],
        to: [f32; 3],
        color: [f32; 4],
        overlay: bool,
    },
    Triangle {
        a: [f32; 3],
        b: [f32; 3],
        c: [f32; 3],
        color: [f32; 4],
        overlay: bool,
    },
    WireBox {
        center: [f32; 3],
        size: [f32; 3],
        color: [f32; 4],
        overlay: bool,
    },
    /// An imported mesh's triangles, placed by the column-major `world`.
    Mesh {
        mesh: acacia_core::AssetId,
        world: [f32; 16],
        tint: [f32; 4],
    },
    ScreenSquare {
        at: [f32; 3],
        pixels: f32,
        color: [f32; 4],
    },
    ScreenDisc {
        at: [f32; 3],
        pixels: f32,
        color: [f32; 4],
    },
}

/// The frames a surface publishes for the UI to sample. A build without
/// rendering publishes none.
#[cfg(feature = "editor-package-acacia-rendering")]
pub type PublishedFrames = acacia_gpu::TextureConsumer;
#[cfg(not(feature = "editor-package-acacia-rendering"))]
#[derive(Clone)]
pub enum PublishedFrames {}

/// A surface whose new frame is the latest of `frames`: `kind`, `width` by
/// `height`, with `overlay` drawn over it.
#[derive(Clone)]
pub struct PublishedSurface {
    pub kind: acacia_editor::viewport::ViewportSurfaceKind,
    pub width: u32,
    pub height: u32,
    pub frames: PublishedFrames,
    pub overlay: Option<AuthoringOverlay>,
}

/// What presenting a surface did.
pub enum Presentation {
    Published(PublishedSurface),
    /// Every texture was still shown or sampled, so no frame was rendered.
    Busy,
    /// The surface cannot render.
    Unavailable,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImportedAssetRefresh {
    pub meshes: usize,
    pub materials: usize,
}

#[cfg(feature = "editor-package-acacia-rendering3d")]
pub use crate::viewport::ViewportRenderer;
#[cfg(not(feature = "editor-package-acacia-rendering3d"))]
pub use crate::viewport_base::{GizmoTool, ViewportRenderer};
#[cfg(feature = "editor-package-acacia-rendering3d")]
pub use acacia_gizmos::GizmoTool;
