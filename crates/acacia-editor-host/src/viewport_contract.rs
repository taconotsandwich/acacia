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

impl ViewportDebugStats {
    /// Whether the startup assets already decide the startup render: some
    /// are loading, failed or missing, or none are sprites or tilesets.
    pub fn startup_assets_settled(&self) -> bool {
        self.asset_loading > 0
            || self.asset_failed > 0
            || self.asset_missing > 0
            || (self.asset_preload_sprites == 0 && self.asset_preload_tilesets == 0)
    }

    /// Whether the last frame prepared a sprite or tile atlas the texture
    /// store can bind.
    pub fn startup_atlases_viewable(&self) -> bool {
        self.prepared_viewable_atlases > 0 || self.prepared_tile_viewable_atlases > 0
    }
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

/// A surface whose World View published a new frame: `kind`, `width` by
/// `height`, with `overlay` drawn over it. The UI samples the frame where
/// the World View that drew it publishes its frames.
#[derive(Clone)]
pub struct PublishedSurface {
    pub kind: acacia_editor::viewport::ViewportSurfaceKind,
    pub width: u32,
    pub height: u32,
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

/// The transform gizmo the Viewport shows for the active tool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GizmoTool {
    Move,
    Rotate,
    Scale,
}

/// A world-space game-UI canvas, as the World View places and picks it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorldSpaceCanvas {
    pub entity: acacia_core::Entity,
    /// The entity whose transform places the canvas in the world.
    pub placement: Option<acacia_core::Entity>,
    pub world_size: [f32; 2],
    pub sort_order: i32,
}

/// The game-UI hooks the World View calls, so it names no UI crate. The
/// editor host links them.
pub struct GameUiHooks {
    pub package: &'static str,
    /// The world-space canvases of a world under a policy.
    pub world_space_canvases:
        fn(&acacia_ecs::World, acacia_ecs::ActivityPolicyKind) -> Vec<WorldSpaceCanvas>,
    /// The `data-acacia-id` of the authored element at a window position on
    /// the one canvas a UI-document preview world mounts.
    pub element_at: fn(&acacia_ecs::World, [f32; 2]) -> Option<String>,
    /// The canvas-layout rect `[x, y, width, height]` of the element carrying
    /// an id on that canvas.
    pub element_rect: fn(&acacia_ecs::World, &str) -> Option<[f32; 4]>,
    /// Outline a rect on that canvas in a color at a thickness, or clear the
    /// outline. A world that never had one gets none.
    pub highlight: fn(&mut acacia_ecs::World, Option<[f32; 4]>, [f32; 4], f32),
}

/// The linked game-UI hooks.
pub fn game_ui_hooks() -> Option<&'static GameUiHooks> {
    acacia_editor_protocol::editor_registry()
        .entries::<GameUiHooks>()
        .first()
}

/// The world-space canvases of `world` under `policy`, none without linked
/// game UI.
pub fn world_space_canvases(
    world: &acacia_ecs::World,
    policy: impl Into<acacia_ecs::ActivityPolicyKind>,
) -> Vec<WorldSpaceCanvas> {
    game_ui_hooks().map_or_else(Vec::new, |hooks| {
        (hooks.world_space_canvases)(world, policy.into())
    })
}
