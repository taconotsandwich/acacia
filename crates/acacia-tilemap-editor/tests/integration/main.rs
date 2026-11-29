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
    app: model_app,
    compile_renderer: |_| Ok(None),
};

/// The test World View's app with the mesh components a model's nodes carry,
/// which the editor app's 3D renderer registers in its World View.
fn model_app() -> acacia_app::App {
    let mut app = authoring_app();
    app.world
        .register_component::<acacia_render3d::MeshFilter3D>("MeshFilter3D");
    app.world
        .register_component::<acacia_render3d::MeshRenderer3D>("MeshRenderer3D");
    let registry = app
        .world
        .resource_mut::<acacia_node::NodeComponentRegistry>();
    acacia_render3d::register_mesh_filter_descriptor(registry);
    acacia_render3d::register_mesh_renderer_descriptor(registry);
    app
}

mod package_extensions;
mod tool;

fn initialize_editor_registry() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let mut registry = acacia_editor_protocol::EditorRegistry::default();
        acacia_tilemap_editor::register(&mut registry);
        tool::register(&mut registry);
        acacia_editor_protocol::install_editor_registry(registry);
    });
}
