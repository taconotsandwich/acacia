//! `TilemapRenderPlugin3D`: the presentation half of Tilemap3D. It draws
//! every chunk through the render3d static instance batches, so it needs
//! `RenderPlugin3D` and a material plugin to show anything.

use acacia_app::{App, Plugin};
use acacia_ecs::Phase;

use super::plugin::HYDRATE_TILEMAP3D_SET;
use super::render::{build_tilemap3d_batches_system, Tilemap3DRenderCache};

/// The `PreRender` set that rebuilds the batches of changed chunks: after
/// hydration and transform propagation, before the static instance layout
/// and upload, so a chunk built this frame draws this frame.
pub const BUILD_TILEMAP3D_BATCHES_SET: &str = "BuildTilemap3DBatches";

pub struct TilemapRenderPlugin3D;

impl Plugin for TilemapRenderPlugin3D {
    fn build(&self, app: &mut App) {
        // `App::add_plugin` does not deduplicate; a second build would add
        // the system twice.
        if app.world.get_resource::<Tilemap3DRenderCache>().is_some() {
            return;
        }
        app.add_resource(Tilemap3DRenderCache::default());
        app.add_exclusive_system_to_set(
            Phase::PreRender,
            BUILD_TILEMAP3D_BATCHES_SET,
            build_tilemap3d_batches_system,
        );
        for (before, after) in [
            (HYDRATE_TILEMAP3D_SET, BUILD_TILEMAP3D_BATCHES_SET),
            ("PropagateTransforms", BUILD_TILEMAP3D_BATCHES_SET),
            (BUILD_TILEMAP3D_BATCHES_SET, "PrepareStaticInstanceLayout"),
            (BUILD_TILEMAP3D_BATCHES_SET, "UploadStaticInstances"),
        ] {
            app.schedule
                .configure_set_order(Phase::PreRender, before, after);
        }
    }
}
