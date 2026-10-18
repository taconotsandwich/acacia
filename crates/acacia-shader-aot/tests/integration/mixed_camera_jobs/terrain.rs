//! A terrain drawing into the image of a Camera3D.

use acacia_app::App;
use acacia_ecs::hierarchy::Parent;
use acacia_gpu::GpuDevice;
use acacia_render::RenderPipeline;
use acacia_terrain::tile_loader::rebuild_derived_tile_data;
use acacia_terrain::{
    HeightmapFormat, HoleMask, StreamingConfig, Terrain3D, TerrainData, TerrainDebugSettings,
    TerrainRenderPlugin, TerrainTile, TileData, TileState,
};
use glam::{UVec2, Vec2};

use super::{
    check_same_under_4x, fill_green, glowing_blue, loaded, pixel, render, world_space_app, Extra,
    Pixel, SIZE,
};

/// The width of the terrain's one tile, which is also how far its one
/// clipmap ring reaches across.
const TILE_SIZE: f32 = 512.0;
const HEIGHT_RANGE: (f32, f32) = (-60.0, -40.0);
const RESOLUTION: u32 = 4;

/// A flat terrain 50 units below the camera of a [`world_space_app`], one
/// tile centred under it. The camera sees the terrain on the rows below the
/// middle one.
const TERRAIN: Extra = Extra {
    registries: &[("acacia-terrain3d", acacia_terrain::TERRAIN_SHADER_VARIANTS)],
    setup: add_terrain,
};

fn add_terrain(app: &mut App) {
    app.add_plugin(TerrainRenderPlugin);
    app.world.register_component::<Terrain3D>("Terrain3D");
    app.world.register_component::<TerrainTile>("TerrainTile");
    app.world.register_component::<Parent>("Parent");
    let format = HeightmapFormat::R16Unorm;
    // Every height halfway up the range.
    let mut tile = TileData {
        coord: UVec2::ZERO,
        heightmap: [0x00, 0x80].repeat((RESOLUTION * RESOLUTION) as usize),
        heightmap_mips: Vec::new(),
        splatmaps: Vec::new(),
        hole_mask: HoleMask::new(RESOLUTION),
        detail_density: Vec::new(),
        normal_map: Vec::new(),
    };
    rebuild_derived_tile_data(&mut tile, format, HEIGHT_RANGE, TILE_SIZE).unwrap();
    let data = TerrainData {
        grid_size: UVec2::ONE,
        tile_world_size: TILE_SIZE,
        height_range: HEIGHT_RANGE,
        heightmap_resolution: RESOLUTION,
        heightmap_format: format,
        splatmap_resolution: RESOLUTION,
        layers: Vec::new(),
        collision_resolution: 0,
        friction: 1.0,
        restitution: 0.0,
        collision_groups_membership: u32::MAX,
        collision_groups_filter: u32::MAX,
        tile_path_prefix: String::new(),
    };
    let terrain = app.world.spawn();
    app.world.add_component(
        terrain,
        Terrain3D {
            terrain_data: loaded(data),
            grid_size: UVec2::ONE,
            tile_world_size: TILE_SIZE,
            world_origin_xz: Vec2::splat(-TILE_SIZE / 2.0),
            clipmap_levels: 1,
            clipmap_base_resolution: 64,
            collision_resolution: 0,
            streaming_config: StreamingConfig::default(),
        },
    );
    let tile_entity = app.world.spawn();
    app.world.add_component(
        tile_entity,
        TerrainTile {
            coord: UVec2::ZERO,
            state: TileState::Active,
            tile_data: Some(loaded(tile)),
            dirty_region: None,
            pending_collider_rebuild: false,
            target_mip: 0,
            scripted: true,
        },
    );
    app.world.add_component(tile_entity, Parent(terrain));
}

/// The image the camera of a [`world_space_app`] with the [`TERRAIN`] draws
/// with the terrain's LOD overlay on and its G-buffer pass off, over a
/// target filled with green.
fn overlay_image(gpu: &GpuDevice) -> Vec<u8> {
    let (mut app, target, _) = world_space_app(gpu, 1, glowing_blue(), TERRAIN);
    app.world.resource_mut::<TerrainDebugSettings>().lod_overlay = true;
    let pipeline = app.world.resource_mut::<RenderPipeline>();
    for id in ["acacia::render2d", "acacia::terrain_gbuffer"] {
        pipeline.set_feature_enabled(id, false);
    }
    fill_green(&app, &target, gpu);
    render(&mut app, &target, gpu)
}

#[test]
fn the_terrain_lod_overlay_draws_over_the_image_of_the_camera() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let pixels = overlay_image(&gpu);
    // The middle row, where the camera sees no terrain.
    let got = [8, 24, 40].map(|x| pixel(&pixels, x));
    let want = [Pixel::Reddish, Pixel::Bluish, Pixel::Reddish];
    assert!(
        want.iter().zip(got).all(|(want, got)| want.matches(got)),
        "got {got:?}, want {want:?}"
    );
}

#[test]
fn a_terrain_draws_its_lod_overlay() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let pixels = overlay_image(&gpu);
    // The middle of a row well below the middle one.
    let start = ((56 * SIZE + SIZE / 2) * 4) as usize;
    let got: [u8; 4] = pixels[start..start + 4].try_into().unwrap();
    // The finest band of the overlay, in the target's sRGB.
    let want = Pixel::Is([249, 149, 149, 255]);
    assert!(want.matches(got), "got {got:?}, want {want:?}");
}

#[test]
fn a_terrain_draws_into_the_g_buffer_the_same_under_4x_multisampling() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let want = [Pixel::Reddish, Pixel::Bluish, Pixel::Reddish];
    check_same_under_4x(&gpu, &glowing_blue(), &["acacia::render2d"], TERRAIN, want);
}
