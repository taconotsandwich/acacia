//! A Tilemap3D draws its chunks through the static instance batches: one
//! unlit draw per (chunk, tile part), each cell turned by its orientation.

use acacia_core::engine::ToScript;
use acacia_loader::catalog::TOML_CATALOG_SCHEMA as FIXTURE_CATALOG_SCHEMA;
use acacia_tilemap3d::engine::Tilemap3DHandles;

use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use acacia_app::{App, DefaultPlugins, FrameExecution};
use acacia_core::{Asset, AssetId, AssetState, Entity, ShaderBackend, Vector3, Vector3Int};
use acacia_ecs::{RenderLayers, WorldTransform3D};
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_loader::{AssetServer, Handle, MemoryProvider, TomlCatalog};
use acacia_material::{DrawLists, MaterialStore, UnlitMaterial};
use acacia_mesh::{Mesh, MeshLoader};
use acacia_render::{FrameTarget, FrameTargetDescriptor, camera::CameraClearMode};
use acacia_render3d::{Camera3D, CameraLens, MaterialId, ProjectionType, StaticInstanceBatches};
use acacia_shader::ShaderVariantCache;
use acacia_tilemap3d::{
    CellOrientation, TileCell3D, TileCollision3D, TileDef3D, TileNavigationSource3D, TilePart3D, Tilemap3D,
    TilemapPlugin3D, TilemapRenderPlugin3D,
};
use glam::{Affine3A, Quat, Vec3};

const SIZE: u32 = 96;
const RED: acacia_core::Color = acacia_core::Color::new(1.0, 0.0, 0.0, 1.0);
const GREEN: acacia_core::Color = acacia_core::Color::new(0.0, 1.0, 0.0, 1.0);

struct Scene {
    app: App,
    target: FrameTarget,
    tilemap: Entity,
}

fn shader_library(gpu: &GpuDevice) -> ShaderVariantCache {
    let backend = match gpu.backend().id {
        acacia_rhi::BackendId::METAL => ShaderBackend::Metal,
        acacia_rhi::BackendId::VULKAN => ShaderBackend::Ash,
        acacia_rhi::BackendId::WGPU => ShaderBackend::Wgpu,
        backend => panic!("unsupported renderer backend: {backend:?}"),
    };
    let shaders = acacia_shader_aot::build_shader_library(
        &[
            ("acacia-material", acacia_material::shader_registry::SHADER_VARIANT_SETS),
            ("acacia-light3d", acacia_light3d::shader_registry::VARIANT_SETS),
            ("acacia-render3d", acacia_render3d::shader_registry::VARIANT_SETS),
            ("acacia-render", acacia_render::shader_registry::VARIANT_SETS),
            ("acacia-post", acacia_post::shader_registry::SHARED_VARIANT_SETS),
            ("acacia-post/post3d", acacia_post::shader_registry::POST3D_VARIANT_SETS),
        ],
        &[backend],
    )
    .unwrap();
    ShaderVariantCache::new(Arc::new(shaders))
}

/// Serve the cube mesh at `id` and wait until it loads.
fn load_cube(server: &mut AssetServer, id: AssetId) {
    let bytes = acacia_mesh::encode_mesh(&acacia_mesh::cube_mesh()).unwrap();
    let catalog = format!(
        "schema = {FIXTURE_CATALOG_SCHEMA}\n\n[[groups]]\nid = 1\nfile = \"meshes.bin\"\ncompression = \"none\"\n\n\
         [[entries]]\nasset_id = \"{id}\"\ntype_name = \"{}\"\ncontent_group = 1\n\
         offset = 0\ncompressed_size = {len}\nuncompressed_size = {len}\n\
         dependencies = []\nkeys = [\"project://assets/cube.mesh\"]\n",
        Mesh::TYPE_NAME,
        len = bytes.len(),
    );
    let mut provider = MemoryProvider::new();
    provider.insert(id, bytes);
    server.register_loader(MeshLoader);
    server.add_catalog(TomlCatalog::from_toml(&catalog).unwrap());
    server.add_provider(provider);
    let handle = server.load::<Mesh>(id);
    let deadline = Instant::now() + Duration::from_secs(5);
    while handle.state() == AssetState::Loading {
        assert!(Instant::now() < deadline, "mesh load timed out");
        server.process_dependencies();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(
        handle.state(),
        AssetState::Loaded,
        "{:?}",
        acacia_loader::engine::handle_error(&handle)
    );
}

fn tile(id: u32, mesh: AssetId, material: AssetId, transform: Affine3A) -> TileDef3D {
    TileDef3D {
        id,
        name: String::new(),
        preview: AssetId::NIL,
        parts: vec![TilePart3D {
            mesh,
            material,
            transform,
        }],
        collision: TileCollision3D::None,
        navigation: TileNavigationSource3D::None,
        navigation_area: None,
        shadow_casting_mode: acacia_core::ShadowCastingMode::On,
        properties: HashMap::new(),
        auto_tile: None,
        scene: None,
        draw: true,
    }
}

impl Scene {
    fn new(gpu: &GpuDevice) -> Self {
        let mut app = App::new();
        app.add_plugins(DefaultPlugins);
        app.add_resource(shader_library(gpu));
        acacia_gpu::GpuPlugin::insert_device(&mut app, gpu.clone());
        app.add_plugin(acacia_render3d::RenderPlugin3D);
        acacia_post::install_fullscreen_pipelines(&mut app.world);
        app.add_plugin(acacia_material::UnlitPlugin);
        app.add_plugin(TilemapPlugin3D);
        app.add_plugin(TilemapRenderPlugin3D);
        acacia_render::config::assemble_default_renderers(&mut app.world).unwrap();
        app.add_resource(acacia_render::ScreenSize::new(SIZE, SIZE));
        app.world.register_component::<WorldTransform3D>("WorldTransform3D");
        app.world.register_component::<RenderLayers>("RenderLayers");
        let target = FrameTargetDescriptor::game_view(SIZE, SIZE)
            .with_debug_readback()
            .with_usage(acacia_rhi::TextureUsages::COPY_DST)
            .create(gpu, &mut app.world.resource_mut::<TextureStore>());
        app.add_resource(target.clone());

        // An orthographic camera on +Z looking at the origin: world x in
        // [-3, 3] spans the 96 columns, 16 per unit.
        let camera = app.world.spawn();
        app.world.add_component(
            camera,
            Camera3D::default()
                .with_projection_type(ProjectionType::Orthographic {
                    left: -3.0,
                    right: 3.0,
                    bottom: -3.0,
                    top: 3.0,
                })
                .with_lens(CameraLens {
                    near_clip: 0.1,
                    far_clip: 20.0,
                    ..CameraLens::default()
                })
                .with_clear_mode(CameraClearMode::SolidColor)
                .with_clear_color([0.0, 0.0, 0.0, 1.0]),
        );
        app.world.add_component(
            camera,
            acacia_ecs::Transform3D::identity()
                .with_local_position(Vector3::new(0.0, 0.0, 6.0))
                .with_local_rotation(Quat::from_rotation_y(std::f32::consts::PI).to_script())
                .with_local_scale(Vector3::ONE)
                .to_world(),
        );

        let cube = AssetId::new();
        load_cube(&mut app.world.resource_mut::<AssetServer>(), cube);
        let (red, green) = (AssetId::new(), AssetId::new());
        for (id, base_color) in [(red, RED), (green, GREEN)] {
            app.world
                .resource_mut::<MaterialStore>()
                .insert(MaterialId(id), UnlitMaterial::default().with_base_color(base_color));
        }
        // Tile 0 fills the +X half of its cell, so a turn shows; tile 1
        // fills the cell.
        let half = Affine3A::from_scale_rotation_translation(
            Vec3::new(0.5, 1.0, 1.0),
            Quat::IDENTITY,
            Vec3::new(0.25, 0.0, 0.0),
        );
        let tileset = Handle::new(AssetId::new());
        acacia_loader::engine::handle_set_loading(&tileset);
        acacia_loader::engine::handle_set_loaded(
            &tileset,
            acacia_tilemap3d::engine::new_tileset_3d(vec![
                tile(0, cube, red, half),
                tile(1, cube, green, Affine3A::IDENTITY),
            ])
            .unwrap(),
        );

        let mut tilemap = Tilemap3D::new();
        tilemap.set_tileset_handle(tileset);
        // Cells centred on y = 0 so the middle row crosses them.
        tilemap.set_tile_anchor(Vector3::new(0.5, 0.0, 0.5)).unwrap();
        let turned = CellOrientation::IDENTITY.rotate_y(2);
        for (x, cell) in [
            (0, TileCell3D::new(0, CellOrientation::IDENTITY)),
            (1, TileCell3D::new(0, turned)),
            (2, TileCell3D::new(1, CellOrientation::IDENTITY)),
            (-3, TileCell3D::new(1, CellOrientation::IDENTITY)),
        ] {
            tilemap.set_tile(Vector3Int::new(x, 0, 0), cell).unwrap();
        }
        let entity = app.world.spawn();
        app.world.add_component(entity, tilemap);
        Self {
            app,
            target,
            tilemap: entity,
        }
    }

    fn render(&mut self, gpu: &GpuDevice) -> Vec<u8> {
        {
            let textures = self.app.world.resource::<TextureStore>();
            gpu.write_texture(
                acacia_gpu::api::TexelCopyTextureInfo {
                    texture: textures.texture(self.target.texture).unwrap(),
                    mip_level: 0,
                    origin: Default::default(),
                    aspect: acacia_rhi::TextureAspect::All,
                },
                &[255, 0, 255, 255].repeat((SIZE * SIZE) as usize),
                acacia_rhi::BufferDataLayout {
                    offset: 0,
                    bytes_per_row: Some(SIZE * 4),
                    rows_per_image: Some(SIZE),
                },
                acacia_rhi::Extent3d {
                    width: SIZE,
                    height: SIZE,
                    depth_or_array_layers: 1,
                },
            )
            .unwrap();
        }
        self.app.run_frame(FrameExecution::UpdateAndRender);
        let textures = self.app.world.resource::<TextureStore>();
        pollster::block_on(acacia_gpu::read_texture_rgba8(
            gpu,
            textures.texture(self.target.texture).unwrap(),
            SIZE,
            SIZE,
        ))
    }
}

fn pixel(pixels: &[u8], x: u32) -> [u8; 4] {
    let index = ((SIZE / 2 * SIZE + x) * 4) as usize;
    pixels[index..index + 4].try_into().unwrap()
}

/// `None` checks for the black clear colour, `Some(channel)` for that colour.
fn assert_row(pixels: &[u8], expected: &[(u32, Option<usize>)]) {
    let row: Vec<(u32, [u8; 4])> = (0..SIZE)
        .map(|x| (x, pixel(pixels, x)))
        .filter(|(_, color)| color[..3] != [0, 0, 0])
        .collect();
    for &(x, channel) in expected {
        let got = pixel(pixels, x);
        let ok = match channel {
            None => got == [0, 0, 0, 255],
            Some(channel) => {
                got[channel] > 64
                    && (0..3).all(|other| other == channel || u16::from(got[channel]) > u16::from(got[other]) + 32)
            }
        };
        assert!(ok, "column {x}: {got:?}, want {channel:?}; lit columns: {row:?}");
    }
}

#[test]
fn tilemap3d_floor_draws_its_tiles_with_orientation() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut scene = Scene::new(&gpu);
    let pixels = scene.render(&gpu);
    assert_eq!(
        scene.app.world.resource::<DrawLists>().unlit.len(),
        3,
        "chunk 0 draws tile 0 and tile 1, chunk -1 draws tile 1"
    );
    assert_eq!(
        scene
            .app
            .world
            .resource::<StaticInstanceBatches>()
            .pending_upload_count(),
        0
    );
    // Cell 0 is red on its +X half (columns 56-64), the turned cell 1 on
    // its -X half (64-72); cells 2 and -3 are green throughout.
    let (red, green) = (Some(0), Some(1));
    assert_row(
        &pixels,
        &[
            (8, green),
            (24, None),
            (52, None),
            (60, red),
            (68, red),
            (76, None),
            (88, green),
        ],
    );

    scene
        .app
        .world
        .get_component_mut::<Tilemap3D>(scene.tilemap)
        .unwrap()
        .set_tile(Vector3Int::new(1, 0, 0), TileCell3D::EMPTY)
        .unwrap();
    let pixels = scene.render(&gpu);
    assert_eq!(scene.app.world.resource::<DrawLists>().unlit.len(), 3);
    assert_row(&pixels, &[(8, green), (60, red), (68, None), (88, green)]);
}
