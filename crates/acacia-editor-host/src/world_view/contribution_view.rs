use std::collections::{HashMap, HashSet};

use acacia_core::Entity;
use acacia_editor::play::PlayUICanvasSnapshot;
use acacia_editor_theme::viewport::ViewportPalette;
use glam::Mat4;

use crate::viewport_contract::ViewportViewMode;
use crate::world_view::extensions::{
    WorldViewContext, WorldViewExtension, WorldViewInfo, WorldViewProjection, WorldViewSurface,
};

/// A World View app with only the linked packages' stages and extensions,
/// for tests of what a package contributes without a renderer.
pub struct ContributionView {
    pub app: acacia_app::App,
    pub entity_to_node: HashMap<Entity, String>,
    info: WorldViewInfo,
    extensions: Vec<Box<dyn WorldViewExtension>>,
    skipped: HashSet<uuid::Uuid>,
}

impl ContributionView {
    pub fn new(width: u32, height: u32) -> Self {
        let mut app = acacia_app::App::new();
        app.add_plugins(acacia_app::MinimalPlugins);
        app.add_plugin(acacia_node::NodePlugin);
        acacia_spline::engine::install_splines(&mut app.world);
        app.add_plugin(acacia_loader::AssetLoaderPlugin);
        crate::world_view::stages::apply_world_view_stages(
            &mut app,
            acacia_editor_protocol::editor_registry()
                .entries::<crate::world_view::stages::WorldViewAppStage>()
                .iter()
                .map(|stage| &stage.0),
        );
        let extensions = crate::world_view::extensions::create_world_view_extensions();
        for extension in &extensions {
            extension.install_counters(&mut app);
            extension.initialize(&mut app);
        }
        let window = acacia_window::WindowState {
            width,
            height,
            ..Default::default()
        };
        app.world.insert_resource(window.clone());
        app.world.insert_resource(acacia_window::Windows::from_primary(window));
        app.world.insert_resource(acacia_render::ScreenSize::new(width, height));
        Self {
            app,
            entity_to_node: HashMap::new(),
            info: WorldViewInfo {
                width,
                height,
                scale_factor: 1.0,
                surface: WorldViewSurface::Editor,
                view_mode: ViewportViewMode::D3,
                navigation_overlay_visible: false,
                palette: ViewportPalette::from_theme(),
            },
            extensions,
            skipped: HashSet::new(),
        }
    }

    fn context(&self) -> WorldViewContext<'_> {
        WorldViewContext {
            world: &self.app.world,
            info: self.info,
            selection: &[],
            entity_to_node: &self.entity_to_node,
            projection: self,
        }
    }

    pub fn has_2d_editor_surface(&self) -> bool {
        self.extensions
            .iter()
            .any(|extension| extension.has_2d_surface(&self.app.world))
    }

    pub fn ui_document_element_at_normalized(&self, point: [f32; 2]) -> Option<String> {
        let context = self.context();
        self.extensions
            .iter()
            .find_map(|extension| extension.element_at(&context, point))
    }

    pub fn set_ui_selection_highlight(&mut self, id: Option<String>) {
        for extension in &mut self.extensions {
            extension.set_ui_selection(id.clone());
        }
    }

    pub fn ui_document_selection_highlight_rect(&self) -> Option<[f32; 4]> {
        self.extensions
            .iter()
            .find_map(|extension| extension.selection_rect(&self.app.world))
    }

    pub fn apply_ui_selection_highlight(&mut self) {
        for extension in &mut self.extensions {
            extension.before_update(&mut self.app.world, self.info);
        }
    }

    pub fn apply_runtime_ui_snapshots(
        &mut self,
        snapshots: &[PlayUICanvasSnapshot],
    ) -> Result<(), super::WorldViewError> {
        for extension in &mut self.extensions {
            extension.restore_ui(&mut self.app.world, &self.entity_to_node, &mut self.skipped, snapshots)?;
        }
        Ok(())
    }

    pub fn navigation_overlay_visible(&self) -> bool {
        self.info.navigation_overlay_visible
    }

    pub fn set_navigation_overlay_visible(&mut self, visible: bool) {
        self.info.navigation_overlay_visible = visible;
        for extension in &mut self.extensions {
            extension.navigation_changed(&mut self.app.world, self.info);
        }
    }

    pub fn sync_navigation_overlay_state(&mut self, surface: WorldViewSurface) {
        self.info.surface = surface;
        for extension in &mut self.extensions {
            extension.before_update(&mut self.app.world, self.info);
        }
    }

    pub fn set_view_mode(&mut self, mode: ViewportViewMode) {
        self.info.view_mode = mode;
        self.sync_navigation_overlay_state(self.info.surface);
    }
}

impl WorldViewProjection for ContributionView {
    fn rect_2d(&self) -> Option<[f32; 4]> {
        None
    }
    fn view_projection_3d(&self) -> Mat4 {
        Mat4::IDENTITY
    }
    fn screen_camera_preview_rect(&self) -> Option<(Entity, [u32; 4])> {
        None
    }
    fn screen_camera_rect(&self, _: Entity) -> Option<[u32; 4]> {
        None
    }
    fn viewport_frame_rect(&self) -> Option<[u32; 4]> {
        None
    }
    fn screen_point(&self, _: glam::Vec3) -> Option<[f32; 2]> {
        None
    }
}

#[cfg(test)]
#[path = "../tests/world_view_contribution_view.rs"]
mod tests;
