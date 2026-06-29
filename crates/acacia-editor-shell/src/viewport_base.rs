//! Render-disabled viewport contract for editor builds without acacia-render.

use std::path::PathBuf;
use std::time::Duration;

use acacia_console::CommandResult;
use acacia_editor_runtime::RuntimeUiCanvasSnapshot;
use acacia_node::NodeFile;
use acacia_profiler::ProfilerSnapshot;
use glam::Vec3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GizmoTool {
    Move,
    Rotate,
    Scale,
}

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

pub struct ViewportRenderer {
    width: u32,
    height: u32,
    scale_factor: f64,
    frame: Vec<u8>,
    view_mode: ViewportViewMode,
    selected_node: Option<String>,
}

impl ViewportRenderer {
    pub fn new(width: u32, height: u32) -> Self {
        let width = width.max(1);
        let height = height.max(1);
        Self {
            width,
            height,
            scale_factor: 1.0,
            frame: opaque_black(width, height),
            view_mode: ViewportViewMode::D3,
            selected_node: None,
        }
    }

    pub fn set_mesh_cache_dir(&mut self, _dir: PathBuf) {}

    pub fn set_project_root(&mut self, _dir: PathBuf) {}

    pub fn mount_asset_data_dir(&mut self, _dir: PathBuf) -> Result<(), String> {
        Ok(())
    }

    pub fn execute_command(&mut self, _input: &str) -> CommandResult {
        CommandResult::Error(
            "viewport commands require the acacia-render editor package".to_string(),
        )
    }

    pub fn set_world(&mut self, _node_file: &NodeFile) -> Result<(), String> {
        Ok(())
    }

    pub fn reload_world(&mut self, _world: &NodeFile) -> Result<(), String> {
        Ok(())
    }

    pub fn reload_runtime_world(&mut self, _world: &NodeFile) -> Result<(), String> {
        Ok(())
    }

    pub fn apply_runtime_snapshot(
        &mut self,
        _live: &NodeFile,
        ui_snapshots: &[RuntimeUiCanvasSnapshot],
    ) -> Result<(), String> {
        if ui_snapshots.is_empty() {
            Ok(())
        } else {
            Err("runtime UI snapshots require the acacia-render editor package".to_string())
        }
    }

    pub fn pick_node_at(&self, _x: f32, _y: f32) -> Option<String> {
        None
    }

    pub fn drop_position_at(&self, _x: f32, _y: f32) -> [f32; 3] {
        [0.0, 0.0, 0.0]
    }

    pub fn set_gizmo_tool(&mut self, _tool: GizmoTool) {}

    pub fn set_gizmo_visible(&mut self, _visible: bool) {}

    pub fn set_view_mode(&mut self, mode: ViewportViewMode) {
        self.view_mode = mode;
    }

    pub fn view_mode(&self) -> ViewportViewMode {
        self.view_mode
    }

    pub fn set_selection(&mut self, node_id: Option<String>) {
        self.selected_node = node_id;
    }

    pub fn selected_node_id(&self) -> Option<&str> {
        self.selected_node.as_deref()
    }

    pub fn frame_selected(&mut self) -> bool {
        false
    }

    pub fn frame_node(&mut self, _node_id: &str) -> bool {
        false
    }

    pub fn try_begin_gizmo_drag(&mut self, _x: f64, _y: f64, _start: TransformValues) -> bool {
        false
    }

    pub fn gizmo_drag_to(&self, _x: f64, _y: f64) -> Option<TransformValues> {
        None
    }

    pub fn end_gizmo_drag(&mut self) {}

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn scale_factor(&self) -> f64 {
        self.scale_factor
    }

    pub fn set_screen_camera_preview_target(
        &mut self,
        _width: u32,
        _height: u32,
        _scale_factor: f64,
    ) -> bool {
        false
    }

    pub fn clear_screen_camera_preview_target(&mut self) -> bool {
        false
    }

    pub fn gpu_ready(&self) -> bool {
        false
    }

    pub fn has_pending_readback(&self) -> bool {
        false
    }

    pub fn poll_pending_frame(&mut self) -> Option<Vec<u8>> {
        None
    }

    pub fn render(&mut self) -> Vec<u8> {
        self.frame.clone()
    }

    pub fn render_runtime(&mut self) -> Vec<u8> {
        self.frame.clone()
    }

    pub fn runtime_camera_status(&self) -> String {
        format!(
            "Render package disabled | output {}x{}",
            self.width, self.height
        )
    }

    pub fn orbit_view(&mut self, _dx: f32, _dy: f32) {}

    pub fn pan_view(&mut self, _dx: f32, _dy: f32) {}

    pub fn look_view(&mut self, _dx: f32, _dy: f32) {}

    pub fn zoom_view(&mut self, _delta: f32) {}

    pub fn fly_view(&mut self, _dir: Vec3, _dt: f32) {}

    pub fn frame_origin(&mut self) {}

    pub fn wait_for_pending_readback(&mut self, _timeout: Duration) -> Option<Vec<u8>> {
        None
    }

    pub fn set_profiling_enabled(&mut self, _on: bool) {}

    pub fn export_trace(&self) -> String {
        "{\"traceEvents\":[]}".to_string()
    }

    pub fn profiler_snapshot(&self, _selected: Option<u64>) -> ProfilerSnapshot {
        ProfilerSnapshot {
            summaries: Vec::new(),
            selected_detail: None,
        }
    }

    pub fn debug_stats(&self) -> ViewportDebugStats {
        ViewportDebugStats::default()
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.resize_with_scale(width, height, 1.0);
    }

    pub fn resize_display(&mut self, width: u32, height: u32, scale_factor: f64) {
        self.resize_with_scale(width, height, scale_factor);
    }

    fn resize_with_scale(&mut self, width: u32, height: u32, scale_factor: f64) {
        self.width = width.max(1);
        self.height = height.max(1);
        self.scale_factor = sanitize_scale_factor(scale_factor);
        self.frame = opaque_black(self.width, self.height);
    }
}

fn opaque_black(width: u32, height: u32) -> Vec<u8> {
    let mut frame = vec![0; width as usize * height as usize * 4];
    for pixel in frame.chunks_exact_mut(4) {
        pixel[3] = 255;
    }
    frame
}

fn sanitize_scale_factor(scale_factor: f64) -> f64 {
    if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    }
}
