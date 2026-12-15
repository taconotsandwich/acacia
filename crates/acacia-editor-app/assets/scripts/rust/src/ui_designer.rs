//! Bridge state connecting `EditorShell` (`GameUI` / `AssetPreview`) with the
//! `Phase::EarlyUpdate` ECS system that mounts and inspects the embedded UI
//! designer canvas.

use acacia_core::Entity;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UIDesignerPosition {
    #[default]
    Static,
    Relative,
    Absolute,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum UIDesignerLength {
    #[default]
    Auto,
    Px(f32),
    Percent(f32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct UIDesignerElementBox {
    pub id: String,
    pub parent_id: Option<String>,
    pub tag: String,
    pub rect: [f32; 4],
    pub content_rect: [f32; 4],
    pub parent_content_rect: [f32; 4],
    pub clip_rect: Option<[f32; 4]>,
    pub visible: bool,
    pub can_accept_children: bool,
    pub flex_row: bool,
    pub position: UIDesignerPosition,
    pub insets: [UIDesignerLength; 4],
    pub size: [UIDesignerLength; 2],
    pub paint_order: u32,
    pub depth: u32,
}

/// Desired embedded canvas request written by `GameUI::sync_preview_surfaces`.
#[derive(Clone, Debug, PartialEq)]
pub struct UIDesignerRequest {
    pub active: bool,
    pub canvas_host: Option<Entity>,
    pub document_path: String,
    pub reference_resolution: [f32; 2],
    pub viewport_bounds: [f32; 4],
    pub zoom_scale: f32,
    pub pan: [f32; 2],
    pub selected_element_id: String,
    pub hovered_element_id: Option<String>,
    pub live_selection_rect: Option<[f32; 4]>,
    pub live_drop_rect: Option<[f32; 4]>,
    pub cursor: &'static str,
}

impl Default for UIDesignerRequest {
    fn default() -> Self {
        Self {
            active: false,
            canvas_host: None,
            document_path: String::new(),
            reference_resolution: [960.0, 448.0],
            viewport_bounds: [0.0; 4],
            zoom_scale: 1.0,
            pan: [0.0; 2],
            selected_element_id: String::new(),
            hovered_element_id: None,
            live_selection_rect: None,
            live_drop_rect: None,
            cursor: "default",
        }
    }
}

/// Mounted canvas layout snapshot published by `acacia-ui-editor`'s world hook.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UIDesignerSnapshot {
    pub generation: u64,
    pub mounted_canvas: Option<Entity>,
    pub document_path: String,
    pub revision: u64,
    pub mount_error: Option<String>,
    pub elements: Vec<UIDesignerElementBox>,
}

/// Shared per-`App` bridge hosted on [`crate::surfaces::EditorSurfaces`].
#[derive(Clone, Debug, Default)]
pub struct UIDesignerBridge {
    pub request: UIDesignerRequest,
    pub snapshot: UIDesignerSnapshot,
}
