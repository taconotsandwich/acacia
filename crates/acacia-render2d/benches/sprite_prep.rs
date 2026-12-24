//! CPU instructions of sprite frame preparation while a 2D camera pans over
//! static sprites or a subset moves each frame.

use std::hint::black_box;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use acacia_app::{SortLayer, SortOrder};
use acacia_benchmark_support::{BenchmarkSamples, Instructions, criterion_parameterized_cases_with_setup};
use acacia_core::{Asset, AssetId, Color, Rect};
use acacia_ecs::World;
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_loader::Handle;
use acacia_render::{RenderTargetSettings, ScreenSize};
use acacia_render2d::frame_prep::prepare_sprite_frame_system;
use acacia_render2d::{
    Camera2D, PixelsPerUnit, RENDER2D_SHADER_VARIANTS, Sprite, SpriteAtlasTextures, SpriteInstanceBuffer,
    SpriteNormalMapBindings, SpriteRenderResources, SpriteRenderer, TextureAtlas, YSort,
};
use acacia_rhi::TextureFormat;
use acacia_shader::ShaderVariantCache;
use acacia_shader_aot::build_shader_library;
use acacia_shader_test_support::{shader_backend, texture};
use criterion::{BenchmarkGroup, Criterion, Throughput, criterion_main, measurement::Measurement};
use glam::Vec2;

static SAMPLE_SEED: OnceLock<u64> = OnceLock::new();

fn sample_seed() -> u64 {
    *SAMPLE_SEED.get().expect("benchmark sample seed is initialized")
}

const SCREEN: ScreenSize = ScreenSize::new(1920, 1080);
const PAN: Vec2 = Vec2::new(23.7, 13.3);
const SPRITE_SIZE: f32 = 32.0;

#[derive(Clone, Copy)]
struct CaseParams {
    sprites: u32,
    atlases: u32,
    arena_half: f32,
    update_subset: bool,
}

const INDIE_PAN: CaseParams = CaseParams {
    sprites: 1_000,
    atlases: 4,
    arena_half: 2_000.0,
    update_subset: false,
};
const AA_PAN: CaseParams = CaseParams {
    sprites: 10_000,
    atlases: 16,
    arena_half: 5_000.0,
    update_subset: false,
};
const AAA_PAN: CaseParams = CaseParams {
    sprites: 50_000,
    atlases: 64,
    arena_half: 10_000.0,
    update_subset: false,
};
const INDIE_UPDATE: CaseParams = CaseParams {
    update_subset: true,
    ..INDIE_PAN
};
const AA_UPDATE: CaseParams = CaseParams {
    update_subset: true,
    ..AA_PAN
};
const AAA_UPDATE: CaseParams = CaseParams {
    update_subset: true,
    ..AAA_PAN
};

fn loaded<T: Asset>(value: T) -> Handle<T> {
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, value);
    handle
}

struct Fixture {
    world: World,
    camera: acacia_core::Entity,
    moving: Vec<acacia_core::Entity>,
    arena_half: f32,
    frame: u32,
}

impl Fixture {
    fn pan(&mut self) {
        self.frame += 1;
        let span = self.arena_half * 0.5;
        let travel = PAN * self.frame as f32;
        let position = Vec2::new((travel.x % span) - span * 0.5, (travel.y % span) - span * 0.5);
        let wt = self
            .world
            .get_component_mut::<WorldTransform2D>(self.camera)
            .expect("fixture retains its camera");
        *wt = acacia_ecs::engine::world_transform_2d(position, wt.rotation(), wt.scale());
    }

    fn move_subset(&mut self) {
        let delta = Vec2::new(1.0, 0.5);
        for &entity in &self.moving {
            let tx = self
                .world
                .get_component_mut::<WorldTransform2D>(entity)
                .expect("fixture retains moving sprite");
            *tx = acacia_ecs::engine::world_transform_2d(tx.position() + delta, tx.rotation(), tx.scale());
        }
    }

    fn prepare(&mut self) -> usize {
        prepare_sprite_frame_system(&mut self.world);
        self.world.resource::<SpriteInstanceBuffer>().written()
    }
}

fn fixture(params: CaseParams, gpu: &GpuDevice) -> Fixture {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<SpriteRenderer>("SpriteRenderer");
    world.register_component::<YSort>("YSort");

    let shaders = Arc::new(
        build_shader_library(
            &[
                ("acacia-render", acacia_render::shader_registry::VARIANT_SETS),
                ("acacia-render2d", RENDER2D_SHADER_VARIANTS),
            ],
            &[shader_backend(gpu)],
        )
        .expect("build render2d shader library"),
    );
    let mut textures = TextureStore::new();
    let resources = SpriteRenderResources::new(gpu, &shaders, TextureFormat::Rgba8UnormSrgb, &mut textures)
        .expect("initialize sprite render resources");
    let atlas_tex = texture(gpu, &mut textures, TextureFormat::Rgba8UnormSrgb);

    world.insert_resource(gpu.clone());
    world.insert_resource(textures);
    world.insert_resource(ShaderVariantCache::new(shaders));
    world.insert_resource(RenderTargetSettings::default());
    world.insert_resource(resources);
    world.insert_resource(SpriteAtlasTextures::new());
    world.insert_resource(SpriteNormalMapBindings::new());
    world.insert_resource(SCREEN);
    world.insert_resource(PixelsPerUnit(1.0));

    let atlases: Vec<Handle<TextureAtlas>> = (0..params.atlases)
        .map(|_| {
            loaded(acacia_render2d::engine::texture_atlas_from_data(
                acacia_render2d::engine::TextureAtlasData {
                    gpu_texture: Some(atlas_tex),
                    width: 64,
                    height: 64,
                    ..Default::default()
                },
            ))
        })
        .collect();
    let sprites: Vec<Handle<Sprite>> = atlases
        .iter()
        .map(|atlas| {
            loaded(Sprite::from_atlas(
                atlas.clone(),
                Rect::from_min_max(Vec2::ZERO, Vec2::splat(SPRITE_SIZE)),
                Vec2::splat(0.5),
                1.0,
            ))
        })
        .collect();

    let mut state = sample_seed() ^ u64::from(params.sprites);
    let mut next_unit = || -> f32 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state & 0xFFFF) as f32 / 65535.0
    };

    let mut moving = Vec::new();
    for i in 0..params.sprites {
        // Place ~25% inside the initial 1080p view and the rest across the arena.
        let in_view = i % 4 == 0;
        let (rx, ry) = (next_unit() * 2.0 - 1.0, next_unit() * 2.0 - 1.0);
        let position = if in_view {
            Vec2::new(rx * 960.0, ry * 540.0)
        } else {
            Vec2::new(rx * params.arena_half, ry * params.arena_half)
        };
        let sprite = sprites[(i % params.atlases) as usize].clone();
        let renderer = SpriteRenderer::new(sprite)
            .with_sort_layer(SortLayer::new((i % 2) as u8))
            .with_sort_order(SortOrder::new(((i % 4) as i16) - 1))
            .with_color(Color::new(1.0, 1.0, 1.0, if i % 5 == 0 { 0.7 } else { 1.0 }));
        let entity = world.spawn();
        world.add_component(entity, renderer);
        world.add_component(
            entity,
            acacia_ecs::Transform2D::identity()
                .with_local_position(position)
                .to_world(),
        );
        if i % 2 == 0 {
            world.add_component(entity, YSort);
        }
        if params.update_subset && i % 20 == 0 {
            moving.push(entity);
        }
    }

    let camera = world.spawn();
    world.add_component(camera, Camera2D::default());
    world.add_component(camera, WorldTransform2D::default());

    let mut fixture = Fixture {
        world,
        camera,
        moving,
        arena_half: params.arena_half,
        frame: 0,
    };
    assert!(fixture.prepare() > 0, "fixture must prepare visible sprites");
    fixture
}

fn bench_sprite_prep(c: &mut Criterion<Instructions>, gpu: &GpuDevice) {
    let mut group = c.benchmark_group("render2d_sprite_prep");
    criterion_parameterized_cases_with_setup!(
        group,
        [
            ("render2d.sprites.pan.indie", INDIE_PAN),
            ("render2d.sprites.pan.aa", AA_PAN),
            ("render2d.sprites.pan.aaa", AAA_PAN),
            ("render2d.sprites.update.indie", INDIE_UPDATE),
            ("render2d.sprites.update.aa", AA_UPDATE),
            ("render2d.sprites.update.aaa", AAA_UPDATE),
        ],
        |case_group: &mut BenchmarkGroup<'_, Instructions>, params: &CaseParams| {
            case_group.throughput(Throughput::Elements(u64::from(params.sprites)));
        },
        |b, &params| {
            let mut fixture = fixture(params, gpu);
            b.iter_custom(|iterations| {
                for _ in 0..iterations {
                    fixture.pan();
                    if params.update_subset {
                        fixture.move_subset();
                    }
                    Instructions.start();
                    black_box(fixture.prepare());
                    Instructions.end(());
                }
                Duration::ZERO
            });
        },
    );
    group.finish();
}

fn benchmark_suite(c: &mut Criterion<Instructions>) {
    let samples = BenchmarkSamples::require(&["sample-2d-minimal"])
        .expect("sample-2d-minimal sample must be valid before render2d benchmarks run");
    SAMPLE_SEED
        .set(samples.workload_seed("sample-2d-minimal").unwrap())
        .expect("benchmark sample seed is initialized once");
    let gpu = GpuDevice::new_with_config(&acacia_gpu_test_support::gpu_test_graphics_config())
        .expect("initialize benchmark GPU");
    let info = gpu.adapter_info();
    acacia_benchmark_support::record_context(
        "gpu-adapter",
        &format!("{} ({})", info.name, info.driver.as_deref().unwrap_or("unknown")),
    );
    bench_sprite_prep(c, &gpu);
    gpu.poll_and_destroy().expect("destroy benchmark GPU after completion");
}

acacia_benchmark_support::instruction_group!(benches, benchmark_suite);
criterion_main!(benches);
