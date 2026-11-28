//! The 3D tilemap editor driven through a live editor host: the paint tool,
//! the tileset built from a model, and the surfaces the package's editor code
//! adds when a project enables it.

use acacia_editor_host::render_coordinator::NO_WORLD_VIEW;
use acacia_editor_host::test_support::world_view::{TestWorldView, authoring_app};
use acacia_editor_host::world_view::factory::{WORLD_VIEW_FACTORIES, WorldViewFactory};

// The crate under test registers its routes, World View stages and picking
// with the host, so the tests link it.
extern crate acacia_tilemap_editor;

/// The World View the host creates its apps from: the editor app links a
/// rendering one from the 3D renderer's editor, which these tests leave out.
#[linkme::distributed_slice(WORLD_VIEW_FACTORIES)]
static TEST_WORLD_VIEW: WorldViewFactory = WorldViewFactory {
    package: "acacia-editor",
    headless: |width, height| Box::new(TestWorldView::new(width, height)),
    offscreen: || Err(NO_WORLD_VIEW.into()),
    app: authoring_app,
    compile_renderer: |_| Ok(None),
};

mod package_extensions;
mod tool;
