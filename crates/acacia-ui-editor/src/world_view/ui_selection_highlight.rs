use acacia_ecs::World;
use acacia_editor_host::viewport_contract::game_ui_hooks;
use acacia_editor_host::world_view::extensions::{
    WorldViewContext, WorldViewExtension, WorldViewExtensionProvider, WorldViewGuidePainter,
    WorldViewInfo, WorldViewScreenPreview,
};

const HIGHLIGHT_THICKNESS: f32 = 2.0;

#[derive(Default)]
pub(super) struct UiSelectionHighlight {
    id: Option<String>,
}

impl WorldViewExtension for UiSelectionHighlight {
    fn has_2d_surface(&self, world: &World) -> bool {
        acacia_editor_host::viewport_contract::world_space_canvases(
            world,
            acacia_ecs::IncludeInactive,
        )
        .iter()
        .filter_map(|canvas| canvas.placement)
        .any(|entity| {
            world
                .get_component::<acacia_ecs::GlobalTransform2D>(entity)
                .is_some()
                || world
                    .get_component::<acacia_ecs::LocalTransform2D>(entity)
                    .is_some()
        })
    }

    fn initialize(&self, app: &mut acacia_app::App) {
        app.world
            .insert_resource(acacia_ui_paint::UiScreenCameraAuthoringPreview::default());
    }
    fn element_at(&self, context: &WorldViewContext<'_>, normalized: [f32; 2]) -> Option<String> {
        super::ui_hit_test::ui_document_element_at_normalized(context, normalized)
    }

    fn set_ui_selection(&mut self, id: Option<String>) {
        self.id = id;
    }

    fn selection_rect(&self, world: &World) -> Option<[f32; 4]> {
        (game_ui_hooks()?.element_rect)(world, self.id.as_deref()?)
    }

    fn before_update(&mut self, world: &mut World, info: WorldViewInfo) {
        let Some(hooks) = game_ui_hooks() else {
            return;
        };
        let rect = self.selection_rect(world);
        let color = accent_rgba_f32(info.selection_accent);
        (hooks.highlight)(world, rect, color, HIGHLIGHT_THICKNESS);
    }

    fn draw_guides(&self, context: &WorldViewContext<'_>, painter: &mut dyn WorldViewGuidePainter) {
        super::guides::draw_canvas_guides(context, painter);
    }

    fn set_screen_preview(&self, world: &mut World, preview: Option<WorldViewScreenPreview>) {
        super::screen_camera_preview::set_screen_preview(world, preview);
    }

    fn restore_ui(
        &mut self,
        world: &mut World,
        entity_to_node: &std::collections::HashMap<acacia_core::Entity, String>,
        skipped: &mut std::collections::HashSet<uuid::Uuid>,
        snapshots: &[acacia_editor::play::PlayUiCanvasSnapshot],
    ) -> Result<(), String> {
        super::world_loading::apply_runtime_ui_snapshots(world, entity_to_node, skipped, snapshots)
    }
}

const UI_SELECTION: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: "acacia-ui",
    order: 10,
    create: || Box::<UiSelectionHighlight>::default(),
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(UI_SELECTION);
}

fn accent_rgba_f32(rgba: [u8; 4]) -> [f32; 4] {
    [
        rgba[0] as f32 / 255.0,
        rgba[1] as f32 / 255.0,
        rgba[2] as f32 / 255.0,
        rgba[3] as f32 / 255.0,
    ]
}
