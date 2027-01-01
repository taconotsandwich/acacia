use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use acacia_core::{AssetId, Entity, GizmoPivotMode, GizmoTool, NodePose3D, Rect, TransformSpace, Vector2};
use acacia_editor::play::{PlayUICanvasSnapshot, frame_ring::FrameRing};
use acacia_editor::session::FrameSlotExporter;
use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_node::{NodeData, NodeFile};
use acacia_profiler::{ProfilerSnapshot, ProfilerTarget};
use glam::Vec3;

use crate::viewport_contract::{ImportedAssetRefresh, Presentation, ViewportDebugStats, ViewportViewMode};
use crate::world_view::light_handles::LightEdit;
use crate::world_view::{
    FrameOverride, OrientationHit, ToolHandleOverlayVisual, ViewAxis, WorldView, WorldViewConfiguration,
};
use acacia_editor_protocol::viewport::{GizmoShape, SnapSettings, ToolHandle, ToolShape, ToolView};
use acacia_gizmos::GizmoCameraView;

pub(crate) type PointerRay = fn(f32, f32) -> ([f32; 3], [f32; 3]);

/// What an extension of a test view answers a pointer, in order, and the
/// pointer events it was offered.
#[derive(Default)]
pub(crate) struct PointerScript {
    pub outcomes: std::collections::VecDeque<crate::world_view::extensions::WorldViewPointerOutcome>,
    pub seen: Vec<crate::world_view::extensions::WorldViewPointer>,
}

/// What the view does with the move gizmo an extension placed, as a test
/// scripts it: whether a press grabs it and what its moves answer, in
/// order; and the gizmo calls the view was given.
#[derive(Default)]
pub(crate) struct AnchorScript {
    pub grabs: bool,
    pub outcomes: std::collections::VecDeque<crate::world_view::extensions::WorldViewPointerOutcome>,
    pub seen: Vec<AnchorCall>,
}

/// A gizmo call a test view was given, at buffer pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum AnchorCall {
    Hover([f64; 2]),
    Grab([f64; 2]),
    DragTo([f64; 2]),
    /// The grabbed gizmo was let go, kept where it is or cancelled.
    End {
        keep: bool,
    },
}

/// The app a test World View keeps its world in: the node plugin.
pub fn authoring_app() -> acacia_app::App {
    let mut app = acacia_app::App::new();
    app.add_plugin(acacia_node::NodePlugin);
    app
}

thread_local! {
    pub(crate) static DEBUG_STATS_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A World View that keeps the world it is given and draws nothing.
/// Shared perspective camera override `(eye, target, up, fov_y, far)` for test views.
pub type TestCameraOverride = Arc<std::sync::Mutex<Option<(Vec3, Vec3, Vec3, f32, f32)>>>;

pub struct TestWorldView {
    app: acacia_app::App,
    authored: Option<NodeFile>,
    entity_to_node: std::collections::HashMap<Entity, String>,
    width: u32,
    height: u32,
    scale: f64,
    mode: ViewportViewMode,
    selection: Vec<String>,
    navigation: bool,
    follow: bool,
    profiling: bool,
    available: bool,
    gizmos: Vec<GizmoShape>,
    frame_override: Option<Box<dyn FrameOverride>>,
    pub(crate) pointer_ray: Option<PointerRay>,
    /// The light handle a press anywhere grabs; a drag sets its value to the
    /// pointer's x.
    pub(crate) light_handle: Option<LightEdit>,
    /// The grabbed light handle as it was grabbed, and as it is dragged.
    light_drag: Option<(LightEdit, LightEdit)>,
    /// The node a pick anywhere lands on.
    pub(crate) picked: Option<String>,
    /// The pose a gizmo drag to anywhere moves its node to.
    pub(crate) gizmo_drag: Option<NodePose3D>,
    /// The import generation the view reads, whose failed loads it hands
    /// over.
    pub(crate) import_store: Option<crate::world_view::extensions::WorldViewImportStore>,
    /// Nodes shown at single buffer pixels, which a rectangle meets when it
    /// holds their pixel.
    pub(crate) node_points: Vec<(String, [f32; 2])>,
    /// The box selection marquee the view shows, shared with the test.
    pub(crate) marquee: Rc<Cell<Option<Rect>>>,
    /// What the view's extensions answer a pointer, shared with the test.
    pub(crate) pointer_script: Option<Rc<std::cell::RefCell<PointerScript>>>,
    /// The move gizmo an extension placed, shared with the test.
    pub(crate) anchor_script: Option<Rc<std::cell::RefCell<AnchorScript>>>,
    /// The last gizmo pivot mode set on the view, shared with the test.
    pub(crate) gizmo_pivot: Rc<Cell<Option<GizmoPivotMode>>>,
    /// How many times `frame_origin` was called on the view, shared with the test.
    pub(crate) framed_origin: Rc<Cell<usize>>,
    /// The project root last configured via `set_project_root`.
    pub(crate) project_root: Option<std::path::PathBuf>,
    /// When set, `set_project_import_store` returns an error.
    pub(crate) fail_import_store_mount: bool,
    /// How many times `reload_world` or `reload_runtime_world` ran on this view.
    pub(crate) reload_count: Rc<Cell<usize>>,
    /// The nodes of each `edit_nodes` this view showed.
    pub(crate) edits: Rc<std::cell::RefCell<Vec<Vec<uuid::Uuid>>>>,
    /// When set, `edit_nodes` leaves the edit to a reload.
    pub(crate) refuses_edits: Rc<Cell<bool>>,
    /// When set, `pipelines_need_frame` reports pending render work.
    pub(crate) pipelines_need_frame: Rc<Cell<bool>>,
    /// Return value for `frame_node_bounds`.
    pub(crate) frame_bounds_result: bool,
    /// Last `(center, extents)` passed to `frame_node_bounds`.
    pub(crate) framed_bounds: Rc<Cell<Option<(Vec3, Vec3)>>>,
    /// Pending custom render pipeline fallback diagnostics to drain on tick.
    pub(crate) render_pipeline_diagnostics: Rc<std::cell::RefCell<Vec<String>>>,
    /// World-space drop position returned by `drop_position_at`.
    pub(crate) drop_position: [f32; 3],
    /// Last pixel `(x, y)` passed to `drop_position_at`, shared with tests.
    pub(crate) last_drop_point: Rc<Cell<Option<[f32; 2]>>>,
    /// Optional world bounds returned by `loaded_world_bounds` for thumbnail tests.
    pub(crate) loaded_bounds: Option<([f32; 3], [f32; 3])>,
    /// RGBA8 pixel fill returned by `capture_frame` for thumbnail tests.
    pub(crate) capture_color: [u8; 4],
    /// Last declarative tool handles and visual state set on the test view.
    pub(crate) tool_handles: Vec<ToolHandle>,
    pub(crate) tool_handle_visual: ToolHandleOverlayVisual,
    pub(crate) camera_view: Option<GizmoCameraView>,
    camera_override: Option<TestCameraOverride>,
    pub(crate) gizmo_tool: GizmoTool,
    pub(crate) gizmo_visible: bool,
}

impl TestWorldView {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            app: authoring_app(),
            authored: None,
            entity_to_node: Default::default(),
            width: width.max(1),
            height: height.max(1),
            scale: 1.0,
            mode: ViewportViewMode::D3,
            selection: Vec::new(),
            navigation: false,
            follow: false,
            profiling: acacia_profiler::ProfilerConfig::default().enabled,
            available: true,
            gizmos: Vec::new(),
            frame_override: None,
            pointer_ray: None,
            light_handle: None,
            light_drag: None,
            picked: None,
            gizmo_drag: None,
            import_store: None,
            node_points: Vec::new(),
            marquee: Rc::default(),
            pointer_script: None,
            anchor_script: None,
            gizmo_pivot: Rc::default(),
            gizmo_tool: GizmoTool::Move,
            gizmo_visible: false,
            framed_origin: Rc::default(),
            project_root: None,
            fail_import_store_mount: false,
            reload_count: Rc::default(),
            edits: Rc::default(),
            refuses_edits: Rc::default(),
            pipelines_need_frame: Rc::default(),
            frame_bounds_result: false,
            framed_bounds: Rc::default(),
            render_pipeline_diagnostics: Rc::default(),
            drop_position: [0.0; 3],
            last_drop_point: Rc::default(),
            loaded_bounds: None,
            capture_color: [0, 0, 0, 255],
            tool_handles: Vec::new(),
            tool_handle_visual: ToolHandleOverlayVisual::default(),
            camera_view: None,
            camera_override: None,
        }
    }

    /// Share a mutable perspective camera override (`(eye, target, up, fov_y, far)`)
    /// so external package editor tests can aim this view without linking `acacia-gizmos`.
    pub fn with_camera_override(mut self, camera: TestCameraOverride) -> Self {
        self.camera_override = Some(camera);
        self
    }

    /// Record `call` in the anchor script, when there is one: what it
    /// answers next.
    fn anchor_call(&mut self, call: AnchorCall) -> crate::world_view::extensions::WorldViewPointerOutcome {
        let Some(script) = &self.anchor_script else {
            return Default::default();
        };
        let mut script = script.borrow_mut();
        script.seen.push(call);
        match call {
            AnchorCall::DragTo(_) | AnchorCall::End { .. } => script.outcomes.pop_front().unwrap_or_default(),
            AnchorCall::Hover(_) | AnchorCall::Grab(_) => Default::default(),
        }
    }

    fn keep_world(&mut self, world: &NodeFile) -> Result<(), crate::world_view::WorldViewError> {
        self.reload_count.set(self.reload_count.get() + 1);
        let mut app = authoring_app();
        let canonical = if world.nodes.iter().any(|node| node.instance.is_some()) {
            let project_root = self.project_root.as_deref().ok_or_else(|| {
                crate::world_view::WorldViewError::renderer(std::io::Error::other(
                    "project root is required to load node instances",
                ))
            })?;
            let registry = app
                .world
                .get_resource::<acacia_node::NodeComponentRegistry>()
                .ok_or_else(|| {
                    crate::world_view::WorldViewError::renderer(std::io::Error::other(
                        "node component registry is not registered",
                    ))
                })?;
            let mut failed_loads = Vec::new();
            let (canonical, _) = crate::world_view::canonicalize::canonicalize_project_node_file(
                world,
                &registry,
                false,
                project_root,
                &mut failed_loads,
            )?;
            canonical
        } else {
            world.clone()
        };
        let loaded = acacia_node::load_node_file_into_world_with_sources(&mut app.world, &canonical)
            .map_err(crate::world_view::WorldViewError::renderer)?;
        self.entity_to_node = loaded
            .source_entities
            .into_iter()
            .map(|(node, entity)| (entity, node.to_string()))
            .collect();
        self.app = app;
        self.authored = Some(canonical);
        Ok(())
    }
}

impl WorldView for TestWorldView {
    fn set_project_import_store(
        &mut self,
        _project_root: std::path::PathBuf,
        _target: acacia_asset::ImportTarget,
    ) -> Result<(), acacia_asset::AssetRegistryError> {
        if self.fail_import_store_mount {
            return Err(acacia_asset::AssetRegistryError::Import(
                "simulated import store mount failure".into(),
            ));
        }
        Ok(())
    }

    fn set_project_root(&mut self, project_root: std::path::PathBuf) {
        self.project_root = Some(project_root);
    }

    fn apply_renderer_configuration(
        &mut self,
        _configuration: &dyn WorldViewConfiguration,
    ) -> Result<Vec<String>, crate::world_view::WorldViewError> {
        Ok(Vec::new())
    }

    fn apply_runtime_snapshot(
        &mut self,
        _live: &[NodeData],
        _ui_snapshots: &[PlayUICanvasSnapshot],
    ) -> Result<(), crate::world_view::WorldViewError> {
        Ok(())
    }

    fn capture_frame(
        &mut self,
        _surface: ViewportSurfaceKind,
        _timeout: std::time::Duration,
    ) -> Result<Vec<u8>, crate::world_view::WorldViewError> {
        if !self.available {
            return Err(crate::world_view::WorldViewError::Unavailable);
        }
        Ok(self.capture_color.repeat(self.width as usize * self.height as usize))
    }

    fn clear_frame_override(&mut self) -> bool {
        self.frame_override.take().is_some()
    }

    fn clear_screen_camera_preview_target(&mut self) -> bool {
        false
    }

    fn draws_3d(&self) -> bool {
        true
    }

    fn drop_position_at(&self, x: f32, y: f32) -> [f32; 3] {
        self.last_drop_point.set(Some([x, y]));
        self.drop_position
    }

    fn end_gizmo_drag(&mut self) {}

    fn execute_command(&mut self, _input: &str) -> acacia_console::CommandResult {
        acacia_console::CommandResult::Error("test view command".into())
    }

    fn export_trace(&self) -> String {
        "[]".into()
    }

    fn fly_view(&mut self, _dir: Vec3, _dt: f32) {}

    fn follows_game_camera_effects(&self) -> bool {
        self.follow
    }

    fn frame_node(&mut self, _node_id: &str) -> bool {
        false
    }

    fn frame_node_bounds(&mut self, _node_id: &str, center: Vec3, extents: Vec3) -> bool {
        self.framed_bounds.set(Some((center, extents)));
        self.frame_bounds_result
    }

    fn frame_origin(&mut self) {
        self.framed_origin.set(self.framed_origin.get() + 1);
    }

    fn frame_selected(&mut self) -> bool {
        false
    }

    fn frame_slot_exporter(&self) -> Option<Arc<dyn FrameSlotExporter>> {
        None
    }

    fn gizmo_drag_to(&self, _x: f64, _y: f64) -> Option<NodePose3D> {
        self.gizmo_drag
    }

    fn gpu_ready(&self) -> bool {
        self.available
    }

    fn has_pending_readback(&self) -> bool {
        false
    }

    fn height(&self) -> u32 {
        self.height
    }

    fn loaded_world_bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        self.loaded_bounds
    }

    fn look_view(&mut self, _dx: f32, _dy: f32) {}

    fn navigation_overlay_visible(&self) -> bool {
        self.navigation
    }

    fn needs_more_frames(&self) -> bool {
        false
    }

    fn orbit_view(&mut self, _dx: f32, _dy: f32) {}

    fn pan_view(&mut self, _dx: f32, _dy: f32) {}

    fn pick_node_at(&self, _x: f32, _y: f32) -> Option<String> {
        self.picked.clone()
    }

    fn pipelines_need_frame(&self) -> bool {
        self.pipelines_need_frame.get()
    }

    fn poll_pending_frame(&mut self) -> Option<Vec<u8>> {
        None
    }

    fn present(&mut self, surface: ViewportSurfaceKind) -> Presentation {
        if !self.available {
            return Presentation::Unavailable;
        }
        Presentation::Published(crate::viewport_contract::PublishedSurface {
            kind: surface,
            width: self.width,
            height: self.height,
            overlay: None,
        })
    }

    fn present_ring_frame(&mut self, _ring: &FrameRing) -> Presentation {
        Presentation::Unavailable
    }

    fn profiler_snapshot(&self, selected: Option<u64>) -> ProfilerSnapshot {
        match self.app.world.get_resource::<acacia_app::ProfilerStateRes>() {
            Some(state) => state.0.snapshot(selected, 128),
            None => ProfilerSnapshot {
                target: ProfilerTarget::EditorViewport,
                summaries: Vec::new(),
                selected_frame: None,
            },
        }
    }

    fn profiling_enabled(&self) -> bool {
        self.profiling
    }

    fn ray_at(&self, x: f32, y: f32) -> ([f32; 3], [f32; 3]) {
        self.pointer_ray.map_or(([0.0; 3], [0.0, 0.0, -1.0]), |ray| ray(x, y))
    }

    fn read_presented_frame(&self) -> Result<(Vec<u8>, u32, u32), crate::world_view::WorldViewError> {
        Ok((
            [0, 0, 0, 255].repeat(self.width as usize * self.height as usize),
            self.width,
            self.height,
        ))
    }

    fn refresh_imported_assets(
        &mut self,
        _changed: &[AssetId],
        _removed: &[AssetId],
    ) -> Result<ImportedAssetRefresh, crate::world_view::WorldViewError> {
        Ok(ImportedAssetRefresh::default())
    }

    fn edit_nodes(&mut self, nodes: &[NodeData]) -> bool {
        let Some(authored) = self.authored.as_mut().filter(|_| !self.refuses_edits.get()) else {
            return false;
        };
        for node in nodes {
            let Some(shown) = authored.nodes.iter_mut().find(|shown| shown.id == node.id) else {
                return false;
            };
            shown.transform_3d.clone_from(&node.transform_3d);
            shown.transform_2d.clone_from(&node.transform_2d);
            shown.name.clone_from(&node.name);
            shown.components.remove(acacia_editor::state::DISABLED_COMPONENT_KEY);
            shown.components.extend(node.components.clone());
        }
        self.edits.borrow_mut().push(nodes.iter().map(|node| node.id).collect());
        true
    }

    fn reload_runtime_world(&mut self, world: &NodeFile) -> Result<(), crate::world_view::WorldViewError> {
        self.reload_world(world)
    }

    fn take_failed_loads(&mut self) -> Vec<acacia_asset::FailedLoad> {
        self.import_store.as_ref().map_or_else(
            Vec::new,
            crate::world_view::extensions::WorldViewImportStore::take_failed_loads,
        )
    }

    fn reload_world(&mut self, world: &NodeFile) -> Result<(), crate::world_view::WorldViewError> {
        self.keep_world(world)
    }

    fn render_runtime(&mut self) -> Vec<u8> {
        [0, 0, 0, 255].repeat(self.width as usize * self.height as usize)
    }

    fn resize(&mut self, width: u32, height: u32) {
        self.width = width.max(1);
        self.height = height.max(1);
        self.scale = 1.0;
    }

    fn resize_display(&mut self, width: u32, height: u32, scale_factor: f64) {
        self.width = width.max(1);
        self.height = height.max(1);
        self.scale = scale_factor;
    }

    fn runtime_camera_status(&self) -> String {
        String::new()
    }

    fn scale_factor(&self) -> f64 {
        self.scale
    }

    fn screen_point(&self, _world: [f32; 3]) -> Option<[i32; 2]> {
        None
    }

    fn selection(&self) -> &[String] {
        &self.selection
    }

    fn sync_snapshot(&mut self, _snapshot: &acacia_editor::state::EditorPanelSnapshot) {}

    fn extension_pointer(
        &mut self,
        pointer: crate::world_view::extensions::WorldViewPointer,
    ) -> crate::world_view::extensions::WorldViewPointerOutcome {
        let Some(script) = &self.pointer_script else {
            return Default::default();
        };
        let mut script = script.borrow_mut();
        script.seen.push(pointer);
        script.outcomes.pop_front().unwrap_or_default()
    }

    fn set_extension_gizmos(&mut self, shapes: Vec<GizmoShape>) {
        self.gizmos = shapes;
    }

    fn set_follow_game_camera_effects(&mut self, enabled: bool) {
        self.follow = enabled;
    }

    fn set_frame_override(&mut self, frame: Box<dyn FrameOverride>) {
        self.frame_override = Some(frame);
    }

    fn set_gizmo_pivot(&mut self, pivot: GizmoPivotMode) {
        self.gizmo_pivot.set(Some(pivot));
    }

    fn set_gizmo_tool(&mut self, tool: GizmoTool) {
        self.gizmo_tool = tool;
    }

    fn set_gizmo_visible(&mut self, visible: bool) {
        self.gizmo_visible = visible;
    }

    fn set_snap_settings(&mut self, _snap: SnapSettings) {}

    fn set_transform_space(&mut self, _space: TransformSpace) {}

    fn hover_gizmo(&mut self, x: f64, y: f64) -> bool {
        self.anchor_call(AnchorCall::Hover([x, y]));
        false
    }

    fn set_navigation_overlay_visible(&mut self, visible: bool) {
        self.navigation = visible;
    }

    fn set_profiling_enabled(&mut self, on: bool) {
        self.profiling = on;
    }

    fn set_screen_camera_preview_target(&mut self, _width: u32, _height: u32, _scale_factor: f64) -> bool {
        false
    }

    fn set_selection(&mut self, nodes: &[String]) {
        nodes.clone_into(&mut self.selection);
    }

    fn set_tool_shapes(&mut self, _shapes: Vec<ToolShape>) {}

    fn set_tool_handles(&mut self, handles: Vec<ToolHandle>, visual: ToolHandleOverlayVisual) {
        self.tool_handles = handles;
        self.tool_handle_visual = visual;
    }

    fn tool_camera_view(&self) -> GizmoCameraView {
        if let Some(shared) = &self.camera_override
            && let Some((eye, target, up, fov_y, far)) = *shared.lock().unwrap()
        {
            return GizmoCameraView::perspective(
                eye,
                target,
                up,
                fov_y,
                glam::Vec2::new(self.width as f32, self.height as f32),
                0.1,
                far,
            )
            .with_scale_factor(self.scale as f32);
        }
        if let Some(camera) = self.camera_view {
            return camera;
        }
        let size = glam::Vec2::new(self.width as f32, self.height as f32);
        let cam = match self.mode {
            ViewportViewMode::D2 => GizmoCameraView::orthographic_2d(glam::Vec2::ZERO, 10.0, size),
            ViewportViewMode::D3 => GizmoCameraView::perspective(
                Vec3::new(0.0, 0.0, 10.0),
                Vec3::ZERO,
                Vec3::Y,
                core::f32::consts::FRAC_PI_3,
                size,
                0.1,
                200.0,
            ),
        };
        cam.with_scale_factor(self.scale as f32)
    }

    fn pixel_snap_2d_step(&self, enabled: bool) -> Option<f32> {
        (enabled && self.mode == ViewportViewMode::D2).then_some(0.01)
    }

    fn set_ui_selection_highlight(&mut self, _acacia_id: Option<String>) {}

    fn set_view_mode(&mut self, mode: ViewportViewMode) {
        self.mode = mode;
    }

    fn show_preview_markers(&mut self, _markers: &acacia_editor::package::PreviewMarkers, _frame: bool) {}

    fn shows_ring_frame(&self, _ring: &FrameRing) -> bool {
        false
    }

    fn startup_stats(&self) -> ViewportDebugStats {
        ViewportDebugStats::default()
    }

    fn tool_view(&self) -> ToolView {
        ToolView {
            view_projection: glam::Mat4::IDENTITY.to_cols_array(),
            size: [self.width as f32, self.height as f32],
        }
    }

    fn trim_presentation(&mut self) {}

    fn try_begin_gizmo_drag(&mut self, _x: f64, _y: f64, _start: NodePose3D) -> bool {
        false
    }

    fn ui_document_element_at_normalized(&self, _normalized: [f32; 2]) -> Option<String> {
        None
    }

    fn view_mode(&self) -> ViewportViewMode {
        self.mode
    }

    fn width(&self) -> u32 {
        self.width
    }

    fn world(&self) -> Option<&acacia_ecs::World> {
        self.authored.as_ref().map(|_| &self.app.world)
    }

    fn world_mut(&mut self) -> Option<&mut acacia_ecs::World> {
        if self.authored.is_some() {
            Some(&mut self.app.world)
        } else {
            None
        }
    }

    fn entity_node(&self, entity: Entity) -> Option<&str> {
        self.entity_to_node.get(&entity).map(String::as_str)
    }

    fn node_entity(&self, node: &str) -> Option<Entity> {
        self.entity_to_node
            .iter()
            .find_map(|(&entity, id)| (id == node).then_some(entity))
    }

    fn zoom_view(&mut self, _delta: f32) {}

    fn extension_gizmos(&self) -> &[GizmoShape] {
        &self.gizmos
    }

    fn debug_stats(&self) -> ViewportDebugStats {
        DEBUG_STATS_CALLS.with(|calls| calls.set(calls.get() + 1));
        ViewportDebugStats::default()
    }

    fn align_view(&mut self, _axis: ViewAxis) {}

    fn orientation_at(&self, _x: f64, _y: f64) -> Option<OrientationHit> {
        None
    }

    fn apply_device_loss(&mut self, device_lost: bool) -> bool {
        let lost = device_lost && self.available;
        if lost {
            self.available = false;
        }
        lost
    }

    fn begin_light_drag(&mut self, _x: f64, _y: f64) -> Option<LightEdit> {
        let start = self.light_handle.clone()?;
        self.light_drag = Some((start.clone(), start.clone()));
        Some(start)
    }

    fn light_drag_to(&mut self, x: f64, _y: f64) -> Option<LightEdit> {
        let (_, current) = self.light_drag.as_mut()?;
        current.value = x as f32;
        Some(current.clone())
    }

    fn end_light_drag(&mut self, keep: bool) -> Option<LightEdit> {
        let (start, current) = self.light_drag.take()?;
        Some(if keep { current } else { start })
    }

    fn begin_anchor_drag(&mut self, x: f64, y: f64) -> bool {
        self.anchor_call(AnchorCall::Grab([x, y]));
        self.anchor_script.as_ref().is_some_and(|script| script.borrow().grabs)
    }

    fn anchor_drag_to(&mut self, x: f64, y: f64) -> crate::world_view::extensions::WorldViewPointerOutcome {
        self.anchor_call(AnchorCall::DragTo([x, y]))
    }

    fn end_anchor_drag(&mut self, keep: bool) -> crate::world_view::extensions::WorldViewPointerOutcome {
        self.anchor_call(AnchorCall::End { keep })
    }

    fn nodes_in_rect(&self, rect: Rect) -> Vec<String> {
        self.node_points
            .iter()
            .filter(|(_, point)| rect.contains(Vector2::from_array(*point)))
            .map(|(node, _)| node.clone())
            .collect()
    }

    fn set_marquee(&mut self, rect: Option<Rect>) {
        self.marquee.set(rect);
    }

    fn take_render_pipeline_diagnostics(&mut self) -> Vec<String> {
        std::mem::take(&mut *self.render_pipeline_diagnostics.borrow_mut())
    }
}

#[cfg(test)]
const TEST_WORLD_VIEW: crate::world_view::factory::WorldViewFactory = crate::world_view::factory::WorldViewFactory {
    package: "acacia-editor",
    headless: |width, height| Box::new(TestWorldView::new(width, height)),
    offscreen: || Err(crate::world_view::WorldViewError::Unavailable),
    app: authoring_app,
    compile_renderer: |_| Ok(None),
};

#[cfg(test)]
pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(TEST_WORLD_VIEW);
    registry.add(TEST_VIEWPORT_GESTURES);
    registry.add(TEST_NODE_MOVES);
}

/// The package whose viewport gestures answer with the payload's `n`.
#[cfg(test)]
pub(crate) const GESTURE_PACKAGE: &str = "test-gestures";

#[cfg(test)]
const TEST_VIEWPORT_GESTURES: acacia_editor::package::ViewportGestureProvider =
    acacia_editor::package::ViewportGestureProvider {
        package: GESTURE_PACKAGE,
        apply: |_, payload| {
            acacia_editor::session::EditorCommandResult::no_op(format!("applied {}", payload["n"]), "test", Vec::new())
        },
    };

/// The package whose viewport gestures move the payload's `node` to its
/// `position`, as one undoable transform edit.
#[cfg(test)]
pub(crate) const NODE_MOVES_PACKAGE: &str = "test-node-moves";

#[cfg(test)]
const TEST_NODE_MOVES: acacia_editor::package::ViewportGestureProvider =
    acacia_editor::package::ViewportGestureProvider {
        package: NODE_MOVES_PACKAGE,
        apply: |session, payload| {
            let position: [f32; 3] = serde_json::from_value(payload["position"].clone()).unwrap_or_default();
            session.set_node_transform_3d(
                payload["node"].as_str().unwrap_or_default(),
                position,
                [0.0, 0.0, 0.0, 1.0],
                [1.0, 1.0, 1.0],
            )
        },
    };
