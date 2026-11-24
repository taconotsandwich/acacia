use std::collections::HashMap;

use acacia_app::ProfilerPlugin;
use acacia_ecs::GlobalTransform3D;
use acacia_gizmos::GizmoTool;
use acacia_gpu::GpuDevice;
use acacia_render::CameraClearMode;
use acacia_render3d::Camera3D;
use glam::Vec2;

use crate::viewport_world::build_editor_viewport_app_with_gpu;

#[cfg(feature = "editor-package-acacia-rendering2d")]
use super::camera::spawn_editor_camera_2d;
use super::camera::{
    EDITOR_CAMERA_CLEAR_COLOR, EditorCamera, RenderSurface, perspective_projection,
};
use super::display::{create_frame_target, sync_display_resources};
use super::readback::opaque_black;
use super::{ViewportGpuState, ViewportRenderer, gizmo, grid};
use crate::viewport_contract::ViewportViewMode;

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

    #[cfg(any(test, feature = "test-support"))]
    /// Build without a device for tests that only need the authoring world.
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
        // Per-frame ECS timing (phases + systems) into a ring buffer. The editor
        // profiler panel reads `ProfilerStateRes` back each tick, the same way
        // `render()` reads `GpuDevice`/`TextureStore` after `app.update()`.
        app.add_plugin(ProfilerPlugin);
        #[cfg(feature = "editor-package-acacia-rendering2d")]
        super::profiler::install_output_counters(&mut app);
        // Camera3D is registered by RenderPlugin3D and GlobalTransform3D by the
        // preview app; both registrations are idempotent.
        app.world.register_component::<Camera3D>("Camera3D");
        app.world
            .register_component::<GlobalTransform3D>("GlobalTransform3D");
        #[cfg(feature = "editor-package-acacia-ui")]
        app.world
            .insert_resource(acacia_ui_paint::UiScreenCameraAuthoringPreview::default());
        sync_display_resources(&mut app.world, width, height, 1.0);

        let editor_camera = EditorCamera::default();
        let camera = app.world.spawn();
        app.world.add_component(
            camera,
            Camera3D {
                projection: perspective_projection(width as f32 / height as f32),
                clear_mode: CameraClearMode::SolidColor,
                clear_color: EDITOR_CAMERA_CLEAR_COLOR,
                // Outrank any camera authored in the world so the editor view wins.
                priority: 1000,
                ..Camera3D::default()
            },
        );
        app.world
            .add_component(camera, editor_camera.global_transform());

        #[cfg(feature = "editor-package-acacia-rendering2d")]
        let editor_camera_2d = spawn_editor_camera_2d(&mut app);

        let (gizmo_axes, gizmo_tips) = gizmo::spawn_gizmo_entities(&mut app);
        let grid_entity = grid::spawn_editor_grid(&mut app);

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

        app.world
            .insert_resource(acacia_post::CameraEffectAvailability {
                camera,
                enabled: false,
            });
        Self {
            app,
            camera,
            #[cfg(feature = "editor-package-acacia-rendering2d")]
            editor_camera_2d,
            editor_camera,
            editor_camera_2d_position: Vec2::ZERO,
            editor_camera_2d_world_height: None,
            screen_camera_preview_target: None,
            target,
            width,
            height,
            gpu_state,
            world_entities: Vec::new(),
            entity_to_node: HashMap::new(),
            skipped_runtime_nodes: Default::default(),
            #[cfg(feature = "editor-package-acacia-tweening")]
            tween_preview: None,
            import_store: None,
            project_root: None,
            gizmo_axes,
            gizmo_tips,
            gizmo_tool: GizmoTool::Move,
            gizmo_visible: true,
            selected_node: None,
            gizmo_drag: None,
            grid_entity,
            view_mode: ViewportViewMode::D3,
            view_mode_locked: false,
            navigation_overlay_visible: false,
            command_registry,
            poisoned: false,
            convergence_assets_pending: false,
            follow_game_camera_effects: false,
            followed_camera_effects: None,
            last_frame: opaque_black(width, height),
            pending_readback: None,
            completed_readbacks: 0,
            pipeline_frame_pending: false,
            painted_overlay: Default::default(),
            extension_gizmos: Vec::new(),
            extension_gizmo_points: Vec::new(),
            tool_shapes: Vec::new(),
            tool_meshes: HashMap::new(),
            presentation: None,
            scale_factor: 1.0,
            current_surface: RenderSurface::Editor,
            #[cfg(feature = "editor-package-acacia-ui")]
            ui_selection_highlight_id: None,
        }
    }
}
