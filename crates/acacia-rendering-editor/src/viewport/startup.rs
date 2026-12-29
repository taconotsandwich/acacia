use std::collections::HashMap;

use acacia_app::ProfilerPlugin;
use acacia_core::GizmoTool;
use acacia_ecs::WorldTransform3D;
use acacia_gpu::GpuDevice;

use crate::viewport_world::build_editor_viewport_app_with_gpu;

use super::camera::{
    EDITOR_CAMERA_CLEAR_COLOR, EditorCamera, RenderSurface, editor_camera_3d_clear_color, perspective_pose,
};
use super::display::{create_frame_target, sync_display_resources};
use super::readback::opaque_black;
use super::{PublishedFrames, ViewportGpuState, ViewportRenderer};
use acacia_editor_host::viewport_contract::ViewportViewMode;

impl ViewportRenderer {
    /// Build the headless render app at the given size on the shared test GPU,
    /// with an editor camera but no world yet (call
    /// [`set_world`](Self::set_world) to load one). The editor renders on its
    /// app's device through [`new_with_gpu`](Self::new_with_gpu).
    ///
    /// Returns a renderer even if no GPU adapter is available; in that case
    /// `render()` yields an opaque-black buffer and `gpu_ready()` is false.
    #[cfg(any(test, feature = "test-support"))]
    pub fn new(width: u32, height: u32) -> Self {
        Self::new_with_optional_gpu(width, height, crate::viewport_world::shared_test_gpu())
    }

    /// Build a windowless authoring service without acquiring a GPU device.
    pub fn new_without_gpu(width: u32, height: u32) -> Self {
        Self::new_with_optional_gpu(width, height, None)
    }

    pub fn new_with_gpu(width: u32, height: u32, gpu: GpuDevice) -> Self {
        Self::new_with_optional_gpu(width, height, Some(gpu))
    }

    fn new_with_optional_gpu(width: u32, height: u32, gpu: Option<GpuDevice>) -> Self {
        let width = width.max(1);
        let height = height.max(1);

        let mut app = build_editor_viewport_app_with_gpu(gpu);
        let extensions = acacia_editor_host::world_view::extensions::create_world_view_extensions();
        // Per-frame ECS timing (phases + systems) into a ring buffer. The editor
        // profiler panel reads `ProfilerStateRes` back each tick, the same way
        // `render()` reads `GpuDevice`/`TextureStore` after `app.update()`.
        app.add_plugin(ProfilerPlugin);
        for extension in &extensions {
            extension.install_counters(&mut app);
        }
        // The preview app registers WorldTransform3D; the registration is
        // idempotent.
        app.world.register_component::<WorldTransform3D>("WorldTransform3D");
        for extension in &extensions {
            extension.initialize(&mut app);
        }
        sync_display_resources(&mut app.world, width, height, 1.0);

        let editor_camera = EditorCamera::default();
        let camera = app.world.spawn();
        app.world.add_component(camera, editor_camera.world_transform());

        let view_2d = acacia_editor_protocol::editor_registry()
            .entries::<acacia_editor_host::world_view::view2d::WorldView2dProvider>()
            .iter()
            .min_by_key(|provider| provider.package)
            .map(|provider| (provider.create)(&mut app, EDITOR_CAMERA_CLEAR_COLOR));
        let view_3d = acacia_editor_protocol::editor_registry()
            .entries::<acacia_editor_host::world_view::view3d::WorldView3dProvider>()
            .iter()
            .min_by_key(|provider| provider.package)
            .map(|provider| {
                (provider.create)(
                    &mut app,
                    camera,
                    perspective_pose(editor_camera.world_transform(), width as f32 / height as f32),
                    editor_camera_3d_clear_color(),
                )
            });

        let gpu_state = if app.world.get_resource::<GpuDevice>().is_some() {
            ViewportGpuState::Ready
        } else {
            ViewportGpuState::Unavailable
        };

        let target = create_frame_target(&mut app.world, width, height);

        // Console command registry: builtins (help/find/spawn-empty/...) plus the
        // node commands (node.load). Commands run against this preview world.
        let mut command_registry = acacia_console::CommandRegistry::new();
        acacia_console::register_builtin_commands(&mut command_registry);
        acacia_node::register_node_console_commands(&mut command_registry);

        Self {
            #[cfg(any(test, feature = "test-control"))]
            probe: None,
            app,
            camera,
            editor_camera,
            view_2d,
            view_3d,
            screen_camera_preview_target: None,
            target,
            width,
            height,
            gpu_state,
            world_entities: Vec::new(),
            entity_to_node: HashMap::new(),
            skipped_runtime_nodes: Default::default(),
            frame_override: None,
            import_store: None,
            project_root: None,
            gizmo_tool: GizmoTool::Move,
            gizmo_visible: true,
            gizmo_space: acacia_core::TransformSpace::Global,
            gizmo_pivot: acacia_core::GizmoPivotMode::Pivot,
            gizmo_snap: acacia_gizmos::GizmoSnapSpec::default(),
            pixel_snap_2d: false,
            gizmo_hovered: acacia_gizmos::TransformGizmoPart::None,
            gizmo_active: acacia_gizmos::TransformGizmoPart::None,
            selection: Vec::new(),
            hover_point: None,
            view_turn: None,
            light_drag: None,
            marquee: None,
            gizmo_drag: None,
            anchor_drag: None,
            view_mode: ViewportViewMode::D3,
            view_mode_locked: false,
            navigation_overlay_visible: false,
            command_registry,
            poisoned: false,
            convergence_assets_pending: false,
            follow_game_camera_effects: false,
            last_frame: opaque_black(width, height),
            pending_readback: None,
            completed_readbacks: 0,
            pipeline_frame_pending: false,
            painted_overlay: Default::default(),
            extension_gizmos: Vec::new(),
            tool_shapes: Vec::new(),
            tool_handles: Vec::new(),
            tool_handle_visual: Default::default(),
            tool_meshes: HashMap::new(),
            presentation: None,
            published: PublishedFrames::default(),
            exported_slots: Default::default(),
            scale_factor: 1.0,
            current_surface: RenderSurface::Editor,
            extensions,
        }
    }
}
