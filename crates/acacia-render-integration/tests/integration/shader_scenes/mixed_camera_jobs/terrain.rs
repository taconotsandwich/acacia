//! A terrain drawing into the image of a Camera3D.

mod lighting;
mod views;

use std::f32::consts::{FRAC_PI_2, FRAC_PI_6};

use acacia_app::{App, FrameExecution};
use acacia_core::{AssetId, HeightmapFormat};
use acacia_ecs::WorldTransform3D;
use acacia_ecs::hierarchy::Parent;
use acacia_gpu::{GpuDevice, RenderTextureRegistry, TextureFormat as GpuTextureFormat, TextureStore};
use acacia_light3d::DirectionalLight3D;
use acacia_material::{MaterialStore, PbrMaterial};
use acacia_mesh::primitives::cube_mesh;
use acacia_render::{AcaciaRenderer, FrameTargetDescriptor, FrameTargetKind};
use acacia_render3d::{Camera3D, MaterialId, MeshRenderer};
use acacia_rhi::TextureFormat;
use acacia_shader::ShaderVariantSet;
use acacia_terrain::engine::terrain3d::{
    TerrainDataFields, TerrainTileDataFields, new_terrain_data, new_terrain_tile_data,
};
use acacia_terrain::tile_loader::derived::rebuild_derived_tile_data;
use acacia_terrain::{
    HoleMask, MAX_BASE_RESOLUTION, StreamingConfig, Terrain3D, TerrainDebugSettings, TerrainGpuStorage,
    TerrainPlugin3D, TerrainRenderPlugin3D, TerrainStreamingSource, TerrainTile, TileState,
};
use glam::{Quat, UVec2, Vec2, Vec3};

use super::{
    Extra, Pixel, SIZE, check_same_under_4x, fill_green, glowing_blue, loaded, pixel, render, world_space_app,
};

/// The width of the terrain's one tile, which is also how far its one
/// clipmap ring reaches across.
const TILE_SIZE: f32 = 512.0;
const HEIGHT_RANGE: (f32, f32) = (-60.0, -40.0);
const RESOLUTION: u32 = 4;

/// A flat terrain 50 units below the camera of a [`world_space_app`], one
/// tile centred under it. The camera sees the terrain on the rows below the
/// middle one.
pub(crate) const TERRAIN: Extra = Extra {
    registries: TERRAIN_REGISTRIES,
    setup: |app| add_terrain(app, 64, &[(Vec2::ZERO, HEIGHT_RANGE)]),
};

/// The [`TERRAIN`] with a clipmap base resolution past the largest one it
/// renders with.
const OVERSIZED_TERRAIN: Extra = Extra {
    registries: TERRAIN_REGISTRIES,
    setup: |app| add_terrain(app, 2 * MAX_BASE_RESOLUTION, &[(Vec2::ZERO, HEIGHT_RANGE)]),
};

pub(super) const TERRAIN_REGISTRIES: &[(&str, &[ShaderVariantSet])] =
    &[("acacia-terrain3d", acacia_terrain::TERRAIN_SHADER_VARIANTS)];

pub(super) fn add_terrain(app: &mut App, clipmap_base_resolution: u32, patches: &[(Vec2, (f32, f32))]) {
    app.add_plugin(TerrainRenderPlugin3D);
    app.world.register_component::<Terrain3D>("Terrain3D");
    app.world.register_component::<TerrainTile>("TerrainTile");
    app.world.register_component::<Parent>("Parent");
    for &(centre, height_range) in patches {
        let format = HeightmapFormat::R16Unorm;
        // Every height halfway up the range.
        let mut tile = new_terrain_tile_data(TerrainTileDataFields {
            coord: UVec2::ZERO,
            heightmap: [0x00, 0x80].repeat((RESOLUTION * RESOLUTION) as usize),
            heightmap_mips: Vec::new(),
            splatmaps: Vec::new(),
            hole_mask: HoleMask::new(RESOLUTION),
            detail_density: Vec::new(),
            normal_map: Vec::new(),
        });
        rebuild_derived_tile_data(&mut tile, format, height_range, TILE_SIZE).unwrap();
        let data = new_terrain_data(TerrainDataFields {
            grid_size: UVec2::ONE,
            tile_world_size: TILE_SIZE,
            height_range,
            heightmap_resolution: RESOLUTION,
            heightmap_format: format,
            splatmap_resolution: RESOLUTION,
            layers: Vec::new(),
            collision_resolution: 0,
            friction: 1.0,
            restitution: 0.0,
            collision_filter: acacia_ecs::CollisionFilter {
                membership: u32::MAX,
                mask: u32::MAX,
            },
            tile_path_prefix: String::new(),
        });
        let terrain = app.world.spawn();
        app.world.add_component(
            terrain,
            Terrain3D::default()
                .with_terrain_data(loaded(data))
                .with_grid_size(UVec2::ONE)
                .with_tile_world_size(TILE_SIZE)
                .with_world_origin_xz(centre - Vec2::splat(TILE_SIZE / 2.0))
                .with_clipmap_levels(1)
                .with_clipmap_base_resolution(clipmap_base_resolution)
                .with_collision_resolution(0),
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
                pending_save: false,
                target_mip: 0,
                scripted: true,
            },
        );
        app.world.add_component(tile_entity, Parent(terrain));
    }
}

/// The image the camera of a [`world_space_app`] with the `terrain` draws
/// with the terrain's LOD overlay on and its G-buffer pass off, over a
/// target filled with green.
fn overlay_image(gpu: &GpuDevice, terrain: Extra) -> Vec<u8> {
    let (mut app, target, _, _) = world_space_app(gpu, 1, glowing_blue(), terrain);
    show_lod_overlay_only(&mut app);
    fill_green(&app, &target, gpu);
    render(&mut app, &target, gpu)
}

/// Turns the terrain's LOD overlay on and its G-buffer pass off.
fn show_lod_overlay_only(app: &mut App) {
    app.world.resource_mut::<TerrainDebugSettings>().lod_overlay = true;
    app.world
        .resource_mut::<AcaciaRenderer>()
        .set_feature_enabled("acacia::terrain_gbuffer", false);
}

#[test]
fn the_terrain_lod_overlay_draws_over_the_image_of_the_camera() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let pixels = overlay_image(&gpu, TERRAIN);
    // The middle row, where the camera sees no terrain.
    let got = [8, 24, 40].map(|x| pixel(&pixels, x));
    let want = [Pixel::Reddish, Pixel::Bluish, Pixel::ToneMappedWhite];
    assert!(
        want.iter().zip(got).all(|(want, got)| want.matches(got)),
        "got {got:?}, want {want:?}"
    );
}

/// The pixel in the middle of a row well below the middle one, where the
/// camera of a [`world_space_app`] sees the terrain.
fn below_middle(pixels: &[u8]) -> [u8; 4] {
    let start = ((56 * SIZE + SIZE / 2) * 4) as usize;
    pixels[start..start + 4].try_into().unwrap()
}

/// Checks the camera sees the finest band of the `terrain`'s LOD overlay on
/// the terrain below it.
fn check_lod_overlay(terrain: Extra) {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let got = below_middle(&overlay_image(&gpu, terrain));
    // The finest band of the overlay, in the target's sRGB.
    let want = Pixel::Is([249, 149, 149, 255]);
    assert!(want.matches(got), "got {got:?}, want {want:?}");
}

#[test]
fn a_terrain_draws_its_lod_overlay() {
    check_lod_overlay(TERRAIN);
}

#[test]
fn a_terrain_past_the_largest_base_resolution_draws_at_the_largest() {
    check_lod_overlay(OVERSIZED_TERRAIN);
}

#[test]
fn the_terrain_lod_overlay_draws_into_a_render_texture_of_another_format() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, _, camera3d, _) = world_space_app(&gpu, 1, glowing_blue(), TERRAIN);
    show_lod_overlay_only(&mut app);
    // A window in BGRA, as a swapchain often is, and the camera drawing into
    // an RGBA render texture instead.
    let window = FrameTargetDescriptor::new(
        FrameTargetKind::Swapchain,
        "bgra_window",
        SIZE,
        SIZE,
        TextureFormat::Bgra8UnormSrgb,
    )
    .create(&gpu, &mut app.world.resource_mut::<TextureStore>());
    app.add_resource(window);
    let mut render_textures = RenderTextureRegistry::new();
    let render_texture = render_textures
        .create_with_gpu(
            SIZE,
            SIZE,
            GpuTextureFormat::Rgba8UnormSrgb,
            &gpu,
            &mut app.world.resource_mut::<TextureStore>(),
        )
        .expect("a render texture");
    app.world.insert_resource(render_textures);
    app.world
        .get_component_mut::<Camera3D>(camera3d)
        .unwrap()
        .set_target_texture(acacia_core::engine::texture_ref_from_parts(
            acacia_core::engine::TextureRefParts::Render(render_texture.value()),
        ))
        .unwrap();

    app.run_frame(FrameExecution::UpdateAndRender);

    let texture = app
        .world
        .resource::<RenderTextureRegistry>()
        .get(render_texture)
        .and_then(|target| acacia_gpu::engine::RenderTextureState::of(target).color_texture)
        .expect("the render texture's colour target");
    let textures = app.world.resource::<TextureStore>();
    let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
        &gpu,
        textures.texture(texture).unwrap(),
        SIZE,
        SIZE,
    ));
    let got = below_middle(&pixels);
    // The finest band of the overlay, in the texture's sRGB.
    let want = Pixel::Is([249, 149, 149, 255]);
    assert!(want.matches(got), "got {got:?}, want {want:?}");
}

#[test]
fn a_terrain_draws_into_the_g_buffer_the_same_under_4x_multisampling() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let want = [Pixel::Reddish, Pixel::Bluish, Pixel::ToneMappedWhite];
    check_same_under_4x(&gpu, &glowing_blue(), None, &[], TERRAIN, want);
}

/// A flat PBR floor, its top where the [`TERRAIN`] lies, in the grey,
/// roughness and metalness the terrain draws with no layers.
const GREY_FLOOR: Extra = Extra {
    registries: &[],
    setup: add_grey_floor,
};

fn add_grey_floor(app: &mut App) {
    let material = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(
        material,
        PbrMaterial::default()
            .with_base_color(acacia_core::Color::from_linear(glam::Vec4::new(0.5, 0.5, 0.5, 1.0)))
            .with_metallic(0.0)
            .with_roughness(0.5),
    );
    let floor = app.world.spawn();
    app.world.add_component(
        floor,
        acacia_render3d::engine::mesh_filter_from_handle(loaded(cube_mesh())),
    );
    app.world
        .add_component(floor, MeshRenderer::default().with_material(material));
    app.world.add_component(
        floor,
        acacia_ecs::Transform3D::identity()
            .with_local_position(Vec3::new(0.0, -50.5, 0.0))
            .with_local_rotation(Quat::IDENTITY)
            .with_local_scale(Vec3::new(TILE_SIZE, 1.0, TILE_SIZE))
            .to_world(),
    );
}

/// The pixel [`below_middle`] the camera of a [`world_space_app`] with
/// `extra` draws, lit by a directional light turned by `rotation` from
/// shining along +z.
fn lit_below_middle(gpu: &GpuDevice, extra: Extra, rotation: Quat) -> [u8; 4] {
    lit_below_middle_on_path(gpu, extra, rotation, 2, 1)
}

fn lit_below_middle_on_path(gpu: &GpuDevice, extra: Extra, rotation: Quat, path: i64, sample_count: u32) -> [u8; 4] {
    lit_below_middle_with(gpu, extra, path, sample_count, |app, _| {
        app.world.register_component::<DirectionalLight3D>("DirectionalLight3D");
        let sun = app.world.spawn();
        app.world.add_component(sun, DirectionalLight3D::default());
        app.world.add_component(
            sun,
            acacia_ecs::Transform3D::identity()
                .with_local_position(Vec3::ZERO)
                .with_local_rotation(rotation)
                .with_local_scale(Vec3::ONE)
                .to_world(),
        );
    })
}

fn lit_below_middle_with(
    gpu: &GpuDevice,
    extra: Extra,
    path: i64,
    sample_count: u32,
    lighting: impl FnOnce(&mut App, acacia_core::Entity),
) -> [u8; 4] {
    let (mut app, target, camera, _) = world_space_app(gpu, sample_count, glowing_blue(), extra);
    let config = acacia_render::config::AcaciaRendererConfig {
        asset_type: Some("AcaciaRenderer3DAsset".into()),
        rendering_path: Some(path),
        settings: Default::default(),
        features: if path == 1 {
            vec![acacia_render::config::AcaciaRenderFeatureConfig {
                id: "acacia::light_clusters".into(),
                enabled: true,
                settings: acacia_binary::Table::new(),
                event: None,
                order: None,
            }]
        } else {
            Vec::new()
        },
        drawn_pass_tags: Vec::new(),
    };
    acacia_render::config::apply_authored_pipeline(&mut app.world, &config)
        .expect("the terrain's authored renderer applies");
    lighting(&mut app, camera);
    fill_green(&app, &target, gpu);
    let pixels = render(&mut app, &target, gpu);
    if path == 1 {
        assert!(
            app.world
                .resource::<acacia_render::engine::RhiRenderGraph>()
                .has_resource("light_clusters"),
            "ForwardPlus must build its actual cluster graph"
        );
    }
    below_middle(&pixels)
}

/// A Camera3D on the deferred path draws the terrain it sees, lit with the
/// meshes in the G-buffer.
#[test]
fn a_camera3d_draws_the_terrain_below_it_lit_by_the_deferred_path() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    // Shining straight down onto the terrain.
    let got = lit_below_middle(&gpu, TERRAIN, Quat::from_rotation_x(FRAC_PI_2));
    // The terrain's grey in the light, not the camera's red clear, nor that
    // clear glowing through the terrain where it left the G-buffer's.
    let [r, g, b, a] = got;
    assert!(
        r.abs_diff(g) <= 1 && g.abs_diff(b) <= 1 && a == 255 && r >= 64,
        "got {got:?}, want a lit opaque grey"
    );
}

/// The deferred path lights the terrain as it lights a mesh of the same
/// surface in the same place, from above and from low across it.
#[test]
fn the_deferred_path_lights_the_terrain_as_a_mesh_of_its_surface() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for (rotation, light) in [
        (FRAC_PI_2, "straight down"),
        (FRAC_PI_6, "30 degrees above the horizon"),
    ] {
        let rotation = Quat::from_rotation_x(rotation);
        let terrain = lit_below_middle(&gpu, TERRAIN, rotation);
        let floor = lit_below_middle(&gpu, GREY_FLOOR, rotation);
        assert!(
            terrain.iter().zip(floor).all(|(t, f)| t.abs_diff(f) <= 2),
            "lit {light}, got {terrain:?}, want the floor's {floor:?}"
        );
    }
}

#[test]
fn a_forward_camera_lights_the_terrain_as_a_mesh_of_its_surface() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for path in [0, 1] {
        for samples in [1, 4] {
            for angle in [FRAC_PI_2, FRAC_PI_6] {
                let rotation = Quat::from_rotation_x(angle);
                let terrain = lit_below_middle_on_path(&gpu, TERRAIN, rotation, path, samples);
                let floor = lit_below_middle_on_path(&gpu, GREY_FLOOR, rotation, path, samples);
                assert!(
                    floor[0].abs_diff(floor[1]) <= 1
                        && floor[1].abs_diff(floor[2]) <= 1
                        && floor[0] >= 64
                        && floor[3] == 255,
                    "path {path}, {samples} samples: want a lit grey floor, got {floor:?}"
                );
                assert!(
                    terrain.iter().zip(floor).all(|(t, f)| t.abs_diff(f) <= 3),
                    "path {path}, {samples} samples, angle {angle}: got {terrain:?}, want the forward floor's {floor:?}"
                );
            }
        }
    }
}

fn flat_r16_tile(
    coord: UVec2,
    resolution: u32,
    raw_height: u16,
    height_range: (f32, f32),
    tile_world_size: f32,
) -> acacia_terrain::TerrainTileData {
    let mut tile = new_terrain_tile_data(TerrainTileDataFields {
        coord,
        heightmap: raw_height.to_le_bytes().repeat((resolution * resolution) as usize),
        heightmap_mips: Vec::new(),
        splatmaps: Vec::new(),
        hole_mask: HoleMask::new(resolution),
        detail_density: Vec::new(),
        normal_map: Vec::new(),
    });
    rebuild_derived_tile_data(&mut tile, HeightmapFormat::R16Unorm, height_range, tile_world_size).unwrap();
    tile
}

fn render_streamed_far_terrain(gpu: &GpuDevice, load_distance: f32, mip_streaming: bool, expected_mip: u32) -> Vec<u8> {
    let tile_size = 64.0;
    let resolution = 17;
    let height_range = (-60.0, 0.0);
    // Flat height at y = -10.0 (5/6 up the [-60, 0] range), well above height_min = -60.
    let raw_height = ((50.0_f32 / 60.0) * 65535.0).round() as u16;
    let (mut app, target, camera) = super::composed_mixed_app(gpu, false, TERRAIN_REGISTRIES, true, 1);
    app.add_plugin(TerrainPlugin3D);
    app.add_plugin(TerrainRenderPlugin3D);
    app.world.register_component::<Parent>("Parent");
    app.world
        .register_component::<acacia_ecs::hierarchy::Children>("Children");
    app.world.register_component::<DirectionalLight3D>("DirectionalLight3D");
    super::look_at_z0_from_z111(&mut app, camera);
    *app.world.get_component_mut::<WorldTransform3D>(camera).unwrap() = acacia_ecs::engine::world_transform_3d(
        Vec3::new(0.0, 10.0, 111.0),
        Quat::from_rotation_y(std::f32::consts::PI),
        Vec3::ONE,
    );
    app.world.add_component(camera, TerrainStreamingSource::default());

    let sun = app.world.spawn();
    app.world.add_component(sun, DirectionalLight3D::default());
    app.world.add_component(
        sun,
        acacia_ecs::engine::world_transform_3d(Vec3::ZERO, Quat::from_rotation_x(FRAC_PI_2), Vec3::ONE),
    );

    let data = new_terrain_data(TerrainDataFields {
        grid_size: UVec2::ONE,
        tile_world_size: tile_size,
        height_range,
        heightmap_resolution: resolution,
        heightmap_format: HeightmapFormat::R16Unorm,
        splatmap_resolution: resolution,
        layers: Vec::new(),
        collision_resolution: 0,
        friction: 1.0,
        restitution: 0.0,
        collision_filter: acacia_ecs::CollisionFilter {
            membership: u32::MAX,
            mask: u32::MAX,
        },
        tile_path_prefix: String::new(),
    });
    let mut streaming = StreamingConfig::default();
    streaming.load_distance = load_distance;
    streaming.hysteresis_margin = 50.0;
    streaming.mip_streaming = mip_streaming;
    let terrain = app.world.spawn();
    app.world.add_component(
        terrain,
        Terrain3D::default()
            .with_terrain_data(loaded(data))
            .with_grid_size(UVec2::ONE)
            .with_tile_world_size(tile_size)
            .with_world_origin_xz(Vec2::splat(-tile_size * 0.5))
            .with_clipmap_levels(4)
            .with_clipmap_base_resolution(32)
            .with_collision_resolution(0)
            .with_streaming_config(streaming),
    );
    let tile_entity = app.world.spawn();
    let tile = flat_r16_tile(UVec2::ZERO, resolution, raw_height, height_range, tile_size);
    app.world.add_component(
        tile_entity,
        TerrainTile {
            coord: UVec2::ZERO,
            state: TileState::Active,
            tile_data: Some(loaded(tile)),
            dirty_region: None,
            pending_collider_rebuild: false,
            pending_save: false,
            target_mip: 0,
            scripted: false,
        },
    );
    app.world.set_parent(tile_entity, terrain);

    fill_green(&app, &target, gpu);
    let pixels = render(&mut app, &target, gpu);
    let storage = app.world.get_component::<TerrainGpuStorage>(terrain).unwrap();
    let slot = storage.slot_for(UVec2::ZERO).expect("tile occupies a GPU slot");
    assert_eq!(
        storage.uploaded_heightmap_mip(slot),
        Some(expected_mip),
        "mip_streaming={mip_streaming}, load_distance={load_distance}: uploaded mip must match streaming target"
    );
    pixels
}

#[test]
fn far_terrain_matches_with_mip_streaming_on_and_off() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for (load_distance, streamed_mip) in [(150.0, 1_u32), (100.0, 2_u32)] {
        let streamed = render_streamed_far_terrain(&gpu, load_distance, true, streamed_mip);
        let unstreamed = render_streamed_far_terrain(&gpu, load_distance, false, 0);
        // Row 42 at center hits the elevated y = -10 terrain tile (well above height_min = -60).
        let center_offset = ((42 * SIZE + SIZE / 2) * 4) as usize;
        let ref_px: [u8; 4] = unstreamed[center_offset..center_offset + 4].try_into().unwrap();
        assert!(
            ref_px[0].abs_diff(ref_px[1]) <= 1 && ref_px[1].abs_diff(ref_px[2]) <= 1 && ref_px[0] >= 64,
            "mip {streamed_mip}: reference unstreamed pixel must show lit grey terrain, got {ref_px:?}"
        );
        let got_px: [u8; 4] = streamed[center_offset..center_offset + 4].try_into().unwrap();
        assert!(
            got_px.iter().zip(ref_px).all(|(a, b)| a.abs_diff(b) <= 2),
            "mip {streamed_mip}: streamed terrain pixel {got_px:?} must match unstreamed {ref_px:?}"
        );
        let mismatched = streamed
            .as_chunks::<4>()
            .0
            .iter()
            .zip(unstreamed.as_chunks::<4>().0)
            .filter(|(a, b)| !a.iter().zip(b.iter()).all(|(x, y)| x.abs_diff(*y) <= 2))
            .count();
        assert_eq!(
            mismatched, 0,
            "mip {streamed_mip}: {mismatched} pixels differed between mip_streaming=true and mip_streaming=false"
        );
    }
}

fn spawn_two_tile_step_terrain(app: &mut App, clipmap_levels: u32) -> acacia_core::Entity {
    let tile_size = 128.0;
    let resolution = 17;
    let height_range = (-20.0, 10.0);
    app.add_plugin(TerrainRenderPlugin3D);
    app.world.register_component::<Terrain3D>("Terrain3D");
    app.world.register_component::<TerrainTile>("TerrainTile");
    app.world.register_component::<Parent>("Parent");
    let data = new_terrain_data(TerrainDataFields {
        grid_size: UVec2::new(2, 1),
        tile_world_size: tile_size,
        height_range,
        heightmap_resolution: resolution,
        heightmap_format: HeightmapFormat::R16Unorm,
        splatmap_resolution: resolution,
        layers: Vec::new(),
        collision_resolution: 0,
        friction: 1.0,
        restitution: 0.0,
        collision_filter: acacia_ecs::CollisionFilter {
            membership: u32::MAX,
            mask: u32::MAX,
        },
        tile_path_prefix: String::new(),
    });
    let terrain = app.world.spawn();
    app.world.add_component(
        terrain,
        Terrain3D::default()
            .with_terrain_data(loaded(data))
            .with_grid_size(UVec2::new(2, 1))
            .with_tile_world_size(tile_size)
            .with_world_origin_xz(Vec2::new(-tile_size, -tile_size * 0.5))
            .with_clipmap_levels(clipmap_levels)
            .with_clipmap_base_resolution(64)
            .with_collision_resolution(0),
    );
    // Tile (0, 0) gets slot 0 at y = -20; tile (1, 0) gets slot 1 at y = +10.
    for (coord, raw_height) in [(UVec2::new(0, 0), 0_u16), (UVec2::new(1, 0), u16::MAX)] {
        let tile = flat_r16_tile(coord, resolution, raw_height, height_range, tile_size);
        let entity = app.world.spawn();
        app.world.add_component(
            entity,
            TerrainTile {
                coord,
                state: TileState::Active,
                tile_data: Some(loaded(tile)),
                dirty_region: None,
                pending_collider_rebuild: false,
                pending_save: false,
                target_mip: 0,
                scripted: true,
            },
        );
        app.world.add_component(entity, Parent(terrain));
    }
    terrain
}

fn render_two_tile_shadow_center(gpu: &GpuDevice, clipmap_levels: u32, light_dir: Vec3) -> [u8; 4] {
    let (mut app, target, camera) = super::composed_mixed_app(gpu, false, TERRAIN_REGISTRIES, true, 1);
    let terrain = spawn_two_tile_step_terrain(&mut app, clipmap_levels);
    app.world.register_component::<DirectionalLight3D>("DirectionalLight3D");
    super::look_at_z0_from_z111(&mut app, camera);
    let pitch = 20.0_f32.atan2(32.0);
    *app.world.get_component_mut::<WorldTransform3D>(camera).unwrap() = acacia_ecs::engine::world_transform_3d(
        Vec3::new(-16.0, 0.0, 48.0),
        Quat::from_rotation_y(std::f32::consts::PI) * Quat::from_rotation_x(pitch),
        Vec3::ONE,
    );
    {
        let mut cam = app.world.get_component_mut::<Camera3D>(camera).unwrap();
        let mut exposure = cam.exposure();
        exposure.ev100 = 0.0;
        cam.set_exposure(exposure);
    }
    let sun = app.world.spawn();
    app.world.add_component(
        sun,
        DirectionalLight3D::default()
            .with_intensity(3.0)
            .unwrap()
            .with_casts_shadows(true),
    );
    app.world.add_component(
        sun,
        acacia_ecs::engine::world_transform_3d(
            Vec3::ZERO,
            Quat::from_rotation_arc(Vec3::Z, light_dir.normalize()),
            Vec3::ONE,
        ),
    );
    app.world.resource_mut::<acacia_light3d::ShadowConfig>().depth_bias = 0.0005;

    fill_green(&app, &target, gpu);
    let pixels = render(&mut app, &target, gpu);
    let storage = app.world.get_component::<TerrainGpuStorage>(terrain).unwrap();
    assert_eq!(storage.slot_for(UVec2::new(0, 0)), Some(0));
    assert_eq!(storage.slot_for(UVec2::new(1, 0)), Some(1));
    pixel(&pixels, SIZE / 2)
}

#[test]
fn multi_tile_terrain_casts_shadows_from_the_right_tile_slot() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for clipmap_levels in [1_u32, 2_u32] {
        // Shining from +X (the +10m plateau on tile (1, 0)) down onto tile (0, 0) at -20m casts a shadow.
        let shadowed = render_two_tile_shadow_center(&gpu, clipmap_levels, Vec3::new(-1.0, -1.0, 0.0));
        // Shining from -X (no higher terrain to the west) leaves tile (0, 0) directly lit.
        let lit = render_two_tile_shadow_center(&gpu, clipmap_levels, Vec3::new(1.0, -1.0, 0.0));
        assert!(
            lit[1] >= 64 && lit[0].abs_diff(lit[1]) <= 2 && lit[1].abs_diff(lit[2]) <= 2,
            "clipmap_levels={clipmap_levels}: unblocked west light must illuminate tile (0, 0), got {lit:?}"
        );
        assert!(
            lit[1] >= shadowed[1].saturating_add(48),
            "clipmap_levels={clipmap_levels}: tall tile (1, 0) must shadow tile (0, 0): \
             lit {lit:?}, shadowed {shadowed:?}"
        );
    }
}

#[test]
fn multi_tile_terrain_debug_lod_reads_each_tiles_own_slot() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, camera) = super::composed_mixed_app(&gpu, false, TERRAIN_REGISTRIES, true, 1);
    let terrain = spawn_two_tile_step_terrain(&mut app, 1);
    super::look_at_z0_from_z111(&mut app, camera);
    *app.world.get_component_mut::<WorldTransform3D>(camera).unwrap() = acacia_ecs::engine::world_transform_3d(
        Vec3::new(0.0, 15.0, 48.0),
        Quat::from_rotation_y(std::f32::consts::PI),
        Vec3::ONE,
    );
    show_lod_overlay_only(&mut app);
    fill_green(&app, &target, &gpu);
    let pixels = render(&mut app, &target, &gpu);
    let storage = app.world.get_component::<TerrainGpuStorage>(terrain).unwrap();
    assert_eq!(storage.slot_for(UVec2::new(0, 0)), Some(0));
    assert_eq!(storage.slot_for(UVec2::new(1, 0)), Some(1));

    let sample = |x: u32, y: u32| -> [u8; 4] {
        let start = ((y * SIZE + x) * 4) as usize;
        pixels[start..start + 4].try_into().unwrap()
    };
    // Row 46: right half (x = 48) hits tile (1, 0) at y = +10; left half (x = 16) is sky above tile (0, 0) at y = -20.
    let left = sample(16, 46);
    let right = sample(48, 46);
    let lod0_pink = Pixel::Is([249, 149, 149, 255]);
    assert!(
        Pixel::Reddish.matches(left),
        "left half above low tile (0, 0) must show camera clear, got {left:?}"
    );
    assert!(
        lod0_pink.matches(right),
        "right half over tall tile (1, 0) must show LOD 0 overlay, got {right:?}"
    );
}
