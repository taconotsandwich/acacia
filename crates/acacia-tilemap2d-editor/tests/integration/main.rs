//! The 2D tilemap editor driven through a live editor host: the paint tool,
//! creation menu, and the surfaces the `acacia-tilemap` package adds when
//! enabled.

use acacia_editor_host::test_support::world_view::{TestWorldView, authoring_app};
use acacia_editor_host::world_view::WorldViewError;
use acacia_editor_host::world_view::factory::WorldViewFactory;

extern crate acacia_tilemap2d_editor;
extern crate acacia_tilemap_editor;

const TEST_WORLD_VIEW: WorldViewFactory = WorldViewFactory {
    package: "acacia-editor",
    headless: |width, height| Box::new(TestWorldView::new(width, height)),
    offscreen: || Err(WorldViewError::Unavailable),
    app: authoring_app,
    compile_renderer: |_| Ok(None),
};

mod package_extensions;
mod tool;

fn initialize_editor_registry() {
    acacia_editor_protocol::ensure_editor_registry_with(|registry| {
        acacia_tilemap_editor::register(registry);
        acacia_tilemap2d_editor::register(registry);
        tool::register(registry);
        registry.add(TEST_WORLD_VIEW);
    });
}
