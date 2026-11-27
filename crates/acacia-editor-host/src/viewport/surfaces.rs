use crate::world_view::extensions::{
    WORLD_VIEW_EXTENSIONS, WorldViewExtension, WorldViewExtensionProvider,
};
use acacia_ecs::{IncludeInactive, World};

struct SurfaceExtension;

impl WorldViewExtension for SurfaceExtension {
    fn has_2d_surface(&self, world: &World) -> bool {
        let mut found = false;
        #[cfg(feature = "editor-package-acacia-terrain2d")]
        world.for_each_instance::<acacia_terrain::terrain2d::Terrain2D>(IncludeInactive, |_, _| {
            found = true;
        });
        #[cfg(feature = "editor-package-acacia-tilemap")]
        world.for_each_instance::<acacia_tilemap::Tilemap2D>(IncludeInactive, |_, _| {
            found = true;
        });
        found
    }
}

#[linkme::distributed_slice(WORLD_VIEW_EXTENSIONS)]
static SURFACES: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: "acacia-editor",
    order: 90,
    create: || Box::new(SurfaceExtension),
};
