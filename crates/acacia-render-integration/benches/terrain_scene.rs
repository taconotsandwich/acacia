//! The hills the terrain benchmarks draw: 16 by 16 tiles of the default 256 m,
//! 257 heights to a side, with four blended layers, streamed around the
//! camera.

use acacia_terrain::engine::terrain3d::TerrainDataHandle;
use std::collections::BTreeMap;
use std::f32::consts::{FRAC_PI_2, TAU};

use acacia_app::App;
use acacia_core::{AssetId, HeightmapFormat};
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_ecs::{Entity, WorldTransform3D};
use acacia_gpu::GpuDevice;
use acacia_image::{ImageFormat, Texture, engine::texture_new};
use acacia_light3d::{DirectionalLight3D, ShadowConfig};
use acacia_loader::{AssetError, AssetLoader, AssetServer, Handle, LoadContext};
use acacia_render::FrameTargetDescriptor;
use acacia_terrain::engine::terrain3d::{
    TerrainDataFields, TerrainTileDataFields, new_terrain_data, new_terrain_tile_data,
};
use acacia_terrain::gpu_storage::DEFAULT_LAYER_RESOLUTION;
use acacia_terrain::tile_loader::derived::rebuild_derived_tile_data;
use acacia_terrain::{
    HoleMask, StreamingConfig, Terrain3D, TerrainLayer, TerrainPlugin3D, TerrainRenderPlugin3D, TerrainStreamingSource,
    TerrainTile, TerrainTileData, TileState,
};
use glam::{Quat, UVec2, Vec2, Vec3};

use crate::render_pass_scenes as scenes;

const SIDE: u32 = 16;
const TILE_SIZE: f32 = 256.0;
const RESOLUTION: u32 = 257;
const HEIGHT_RANGE: (f32, f32) = (0.0, 60.0);
const FORMAT: HeightmapFormat = HeightmapFormat::R16Unorm;

/// The part of [`HEIGHT_RANGE`] the hills reach at `position`. The hills
/// repeat with every tile, so all tiles share one content.
fn height(position: Vec2) -> f32 {
    let angle = position / TILE_SIZE * TAU;
    0.5 + 0.35 * angle.x.sin() * angle.y.cos() + 0.04 * (angle.x * 3.0 + angle.y * 2.0).sin()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum View {
    /// A walker's: 1.8 m above the ground, looking to the horizon.
    NearGround,
    /// Straight down from 600 m, with terrain in every pixel.
    FromAbove,
}

impl View {
    fn transform(self, ground: Vec2) -> WorldTransform3D {
        let surface = HEIGHT_RANGE.1 * height(ground);
        let (above, pitch) = match self {
            Self::NearGround => (surface + 1.8, 0.05),
            Self::FromAbove => (600.0, FRAC_PI_2),
        };
        acacia_ecs::engine::world_transform_3d(
            Vec3::new(ground.x, above, ground.y),
            Quat::from_rotation_x(pitch),
            Vec3::ONE,
        )
    }
}

pub(crate) struct Hills {
    pub(crate) app: App,
    pub(crate) sun: Entity,
    camera: Entity,
    view: View,
    terrain: Option<Entity>,
    _tile: Handle<TerrainTileData>,
}

impl Hills {
    /// The sun and the camera of `view`, over the hills with `drawn`.
    pub(crate) fn new(gpu: &GpuDevice, view: View, drawn: bool) -> Self {
        let target = FrameTargetDescriptor::game_view(scenes::WIDTH, scenes::HEIGHT).with_debug_readback();
        let (mut app, camera) = scenes::base_app(gpu, target);
        let tile = load_tile(&mut app);
        app.add_plugin(TerrainPlugin3D);
        app.add_plugin(TerrainRenderPlugin3D);
        app.world.register_component::<Children>("Children");
        app.world.register_component::<Parent>("Parent");
        app.world.add_component(camera, TerrainStreamingSource::default());
        let sun = app.world.spawn();
        app.world
            .add_component(sun, DirectionalLight3D::default().with_casts_shadows(false));
        // Low before the camera: the hills shade the valleys it looks at.
        app.world.add_component(
            sun,
            acacia_ecs::engine::world_transform_3d(
                Vec3::ZERO,
                Quat::from_rotation_y(2.4) * Quat::from_rotation_x(0.25),
                Vec3::ONE,
            ),
        );
        let terrain = drawn.then(|| spawn_terrain(&mut app, tile.id()));
        let mut hills = Self {
            app,
            sun,
            camera,
            view,
            terrain,
            _tile: tile,
        };
        let middle = hills.ground();
        hills.stand_at(middle);
        hills
    }

    /// The hilltop nearest the middle of the terrain, where the camera starts.
    pub(crate) fn ground(&self) -> Vec2 {
        Vec2::splat(TILE_SIZE * (SIDE / 2) as f32) + Vec2::X * (TILE_SIZE / 4.0)
    }

    /// Give the sun four shadow cascades over the first 500 m.
    pub(crate) fn cast_shadows(&mut self, gpu: &GpuDevice) {
        let mut sun = self.app.world.get_component_mut::<DirectionalLight3D>(self.sun);
        sun.as_mut().expect("the sun").set_casts_shadows(true);
        scenes::configure_shadows(
            &mut self.app,
            gpu,
            ShadowConfig {
                cascade_count: 4,
                atlas_size: 2048,
                max_distance: 500.0,
                ..Default::default()
            },
        );
    }

    pub(crate) fn stand_at(&mut self, ground: Vec2) {
        let mut camera = self.app.world.get_component_mut::<WorldTransform3D>(self.camera);
        **camera.as_mut().expect("the camera") = self.view.transform(ground);
    }

    /// The tiles in each state: unloaded, on their way in, and active.
    pub(crate) fn tiles(&self) -> [usize; 3] {
        let mut count = [0; 3];
        for tile in tiles(&self.app, self.terrain) {
            count[match tile.state {
                TileState::Unloaded => 0,
                TileState::Loading | TileState::Loaded => 1,
                TileState::Active => 2,
            }] += 1;
        }
        count
    }

    /// Where the active tiles are in the grid.
    pub(crate) fn active(&self) -> Vec<UVec2> {
        let tiles = tiles(&self.app, self.terrain).into_iter();
        tiles
            .filter(|tile| tile.state == TileState::Active)
            .map(|tile| tile.coord)
            .collect()
    }

    /// Load four tiles at a time, as a game does, instead of all at once.
    pub(crate) fn stream_as_a_game(&mut self) {
        self.configure_streaming(|config| *config = StreamingConfig::default());
    }

    /// Keep the full heights of far tiles on the GPU too. The shaders read no
    /// coarser level, which is all that mip streaming uploads for a far tile,
    /// so its shape would be whatever that memory held.
    pub(crate) fn keep_full_heights(&mut self) {
        self.configure_streaming(|config| config.mip_streaming = false);
    }

    fn configure_streaming(&mut self, change: impl FnOnce(&mut StreamingConfig)) {
        let Some(terrain) = self.terrain else {
            return;
        };
        let terrain = self.app.world.get_component_mut::<Terrain3D>(terrain);
        let mut terrain = terrain.expect("the terrain");
        let mut config = terrain.streaming_config();
        change(&mut config);
        terrain.set_streaming_config(config);
    }
}

fn tiles(app: &App, terrain: Option<Entity>) -> Vec<TerrainTile> {
    let children = terrain.and_then(|terrain| app.world.get_component::<Children>(terrain));
    children
        .iter()
        .flat_map(|children| children.0.iter())
        .map(|&tile| {
            let tile = app.world.get_component::<TerrainTile>(tile);
            TerrainTile::clone(&tile.expect("every child is a tile"))
        })
        .collect()
}

/// Gives the one content of all tiles, whatever the bytes.
struct TileLoader(TerrainTileData);

impl AssetLoader for TileLoader {
    type Asset = TerrainTileData;

    fn load(&self, _bytes: &[u8], _context: &mut LoadContext) -> Result<TerrainTileData, AssetError> {
        Ok(self.0.clone())
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

/// Load the one tile asset every cell lists. The loader has to be there before
/// the terrain's own: a server keeps the first of a type.
fn load_tile(app: &mut App) -> Handle<TerrainTileData> {
    let mut server = app.world.resource_mut::<AssetServer>();
    server.register_loader(TileLoader(tile_content()));
    let tile = server.load_from_bytes(AssetId::new(), &[]);
    assert!(tile.get().is_some(), "the tile loads at once");
    tile
}

/// The terrain, with `tile` in every cell.
fn spawn_terrain(app: &mut App, tile: AssetId) -> Entity {
    let colors = [[70, 110, 40], [120, 90, 60], [130, 130, 130], [200, 190, 150]];
    let layers = colors.into_iter().enumerate().map(|(index, color)| {
        let mut layer = TerrainLayer::new(format!("layer {index}"), checkers(color), Vec2::splat(4.0));
        layer.normal = Some(checkers([128, 128, 255]));
        layer
    });
    let data = new_terrain_data(TerrainDataFields {
        grid_size: UVec2::splat(SIDE),
        tile_world_size: TILE_SIZE,
        height_range: HEIGHT_RANGE,
        heightmap_resolution: RESOLUTION,
        splatmap_resolution: RESOLUTION,
        layers: layers.collect(),
        heightmap_format: FORMAT,
        collision_resolution: 0,
        friction: 0.5,
        restitution: 0.0,
        collision_filter: Default::default(),
        tiles: (0..SIDE * SIDE)
            .map(|index| ([index % SIDE, index / SIDE], tile))
            .collect::<BTreeMap<_, _>>(),
    });
    let streaming = StreamingConfig {
        max_concurrent_loads: u32::MAX,
        ..StreamingConfig::default()
    };
    let terrain = app.world.spawn();
    app.world.add_component(
        terrain,
        Terrain3D::default()
            .with_terrain_data_handle(scenes::loaded(data))
            .with_streaming_config(streaming),
    );
    terrain
}

/// A layer's texture: squares of `color` and of a tenth less of it.
fn checkers(color: [u8; 3]) -> Handle<Texture> {
    let size = DEFAULT_LAYER_RESOLUTION;
    let texels = (0..size * size).flat_map(|index| {
        let dark = (index % size / 64 + index / size / 64) % 2 == 1;
        let [r, g, b] = color.map(|step| if dark { step - step / 10 } else { step });
        [r, g, b, 255]
    });
    scenes::loaded(texture_new(
        size,
        size,
        ImageFormat::Rgba8,
        texels.collect(),
        Vec::new(),
    ))
}

/// The hills of every tile, their normals, and weights that blend all four
/// layers by height.
fn tile_content() -> TerrainTileData {
    let texels = || {
        (0..RESOLUTION * RESOLUTION).map(|index| {
            let texel = Vec2::new((index % RESOLUTION) as f32, (index / RESOLUTION) as f32);
            height(texel / (RESOLUTION - 1) as f32 * TILE_SIZE)
        })
    };
    let heights = texels().flat_map(|height| ((height * f32::from(u16::MAX)) as u16).to_le_bytes());
    let weights = texels().flat_map(|height| {
        let weight = |layer: u8| (1.0 - (height * 3.0 - f32::from(layer)).abs()).max(0.0);
        [0, 1, 2, 3].map(|layer| (weight(layer) * 255.0) as u8)
    });
    let mut tile = new_terrain_tile_data(TerrainTileDataFields {
        coord: UVec2::ZERO,
        heightmap: heights.collect(),
        heightmap_mips: Vec::new(),
        splatmaps: vec![weights.collect()],
        hole_mask: HoleMask::new(RESOLUTION),
        detail_density: vec![0; (RESOLUTION * RESOLUTION) as usize],
        normal_map: Vec::new(),
    });
    rebuild_derived_tile_data(&mut tile, FORMAT, HEIGHT_RANGE, TILE_SIZE).expect("a valid tile");
    tile
}
