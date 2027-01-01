//! CPU instructions of sprite frame preparation while a 2D camera pans over
//! static sprites or a subset moves each frame.

use acacia_core::engine::{ToGlam, ToScript};
use std::hint::black_box;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use acacia_app::{SortLayer, SortOrder};
use acacia_benchmark_support::{BenchmarkSamples, Instructions, criterion_parameterized_cases_with_setup};
use acacia_core::{Asset, AssetId, Color, Entity, Matrix4x4, Rect, Vector2};
use acacia_ecs::engine::{PreviousPoseReader2D, PreviousPoseWatch2D};
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_ecs::{Active, Added, Changed, Children, Component, FixedTimestep, Parent, Transform2D, World};
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_loader::Handle;
use acacia_render::{CullingParams, RenderTargetSettings, ScreenSize};
use acacia_render2d::frame_prep::prepare_sprite_frame_system;
use acacia_render2d::render_feature::cull_2d_entities;
use acacia_render2d::{
    Camera2D, PixelsPerUnit, RENDER2D_SHADER_VARIANTS, Sprite, SpriteAtlasTextures, SpriteInstanceBuffer,
    SpriteNormalMapBindings, SpriteRenderResources, SpriteRenderer, TextureAtlas, YSort, build_view_projection,
    collect_sprites,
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

#[derive(Component, Clone, Copy)]
struct BenchInterpBody2D;

#[derive(Component, Clone, Copy)]
struct BenchPrevPose2D(WorldTransform2D);

fn read_bench_prev(world: &World, entity: Entity) -> Option<WorldTransform2D> {
    world
        .query_one::<(&BenchInterpBody2D, &BenchPrevPose2D), Active, ()>(entity)
        .map(|row| row.get().1.0)
}

fn poll_bench_prev(world: &World, watch: &mut PreviousPoseWatch2D) -> bool {
    let mut any = false;
    world.query_each_tracked::<Entity, Active, Added<BenchInterpBody2D>>(&mut watch.driver_added, |_| any = true);
    world.query_each_tracked::<Entity, Active, Changed<BenchInterpBody2D>>(&mut watch.driver_changed, |_| any = true);
    world.query_each_tracked::<Entity, Active, Added<BenchPrevPose2D>>(&mut watch.previous_added, |_| any = true);
    world.query_each_tracked::<Entity, Active, Changed<BenchPrevPose2D>>(&mut watch.previous_changed, |_| any = true);
    any
}

#[derive(Clone, Copy)]
struct CaseParams {
    sprites: u32,
    atlases: u32,
    arena_half: f32,
    update_subset: bool,
    interpolated_bodies: u32,
    include_cpu_paths: bool,
}

const INDIE_PAN: CaseParams = CaseParams {
    sprites: 1_000,
    atlases: 4,
    arena_half: 2_000.0,
    update_subset: false,
    interpolated_bodies: 0,
    include_cpu_paths: false,
};
const AA_PAN: CaseParams = CaseParams {
    sprites: 10_000,
    atlases: 16,
    arena_half: 5_000.0,
    update_subset: false,
    interpolated_bodies: 0,
    include_cpu_paths: false,
};
const AAA_PAN: CaseParams = CaseParams {
    sprites: 50_000,
    atlases: 64,
    arena_half: 10_000.0,
    update_subset: false,
    interpolated_bodies: 0,
    include_cpu_paths: false,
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
const AA_UPDATE_INTERP_1: CaseParams = CaseParams {
    interpolated_bodies: 1,
    ..AA_UPDATE
};
const AA_UPDATE_INTERP_100: CaseParams = CaseParams {
    interpolated_bodies: 100,
    ..AA_UPDATE
};
const AA_CPU_PATHS_INTERP_1: CaseParams = CaseParams {
    include_cpu_paths: true,
    ..AA_UPDATE_INTERP_1
};
const AA_CPU_PATHS_INTERP_100: CaseParams = CaseParams {
    include_cpu_paths: true,
    ..AA_UPDATE_INTERP_100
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
        let mut wt = self
            .world
            .get_component_mut::<WorldTransform2D>(self.camera)
            .expect("fixture retains its camera");
        *wt = acacia_ecs::engine::world_transform_2d(position, wt.rotation(), wt.scale().to_glam());
    }

    fn move_subset(&mut self) {
        let delta = Vec2::new(1.0, 0.5);
        for &entity in &self.moving {
            let mut tx = self
                .world
                .get_component_mut::<WorldTransform2D>(entity)
                .expect("fixture retains moving sprite");
            *tx = acacia_ecs::engine::world_transform_2d(
                tx.position().to_glam() + delta,
                tx.rotation(),
                tx.scale().to_glam(),
            );
        }
    }

    fn advance_overstep(&mut self) {
        if let Some(mut fixed) = self.world.get_resource_mut::<FixedTimestep>() {
            let step = ((self.frame % 4) + 1) as f32 * 0.2;
            fixed.accumulator = fixed.fixed_delta_secs * step;
        }
    }

    fn prepare(&mut self) -> usize {
        prepare_sprite_frame_system(&mut self.world);
        self.world.resource::<SpriteInstanceBuffer>().written()
    }

    fn run_cpu_paths(&self) -> (usize, usize) {
        let cam_pos = self
            .world
            .get_component::<WorldTransform2D>(self.camera)
            .map(|tx| tx.position())
            .unwrap_or(Vector2::ZERO);
        let vp = build_view_projection(
            &Camera2D::default(),
            cam_pos.to_glam(),
            &SCREEN,
            &acacia_render2d::Render2DSettings::from_ppu(PixelsPerUnit::new(1.0)),
        );
        let culled = cull_2d_entities(&self.world, &CullingParams::new(Matrix4x4::IDENTITY, vp.to_script()));
        let collected = collect_sprites(&self.world);
        (culled.len(), collected.sprites.len())
    }
}

fn fixture(params: CaseParams, gpu: &GpuDevice) -> Fixture {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<Transform2D>("Transform2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<SpriteRenderer>("SpriteRenderer");
    world.register_component::<YSort>("YSort");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world.register_component::<BenchInterpBody2D>("BenchInterpBody2D");
    world.register_component::<BenchPrevPose2D>("BenchPrevPose2D");
    PreviousPoseReader2D::register::<BenchInterpBody2D, BenchPrevPose2D>(&mut world, read_bench_prev, poll_bench_prev);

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
    world.insert_resource(PixelsPerUnit::new(1.0));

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
            loaded(acacia_render2d::engine::sprite_from_atlas(
                atlas.clone(),
                Rect::from_min_max(Vector2::ZERO, Vector2::splat(SPRITE_SIZE)),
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
        let renderer = acacia_render2d::engine::sprite_renderer_from_handle(sprite)
            .with_sort_layer(SortLayer::new((i % 2) as u8))
            .with_sort_order(SortOrder::new(((i % 4) as i16) - 1))
            .with_color(Color::new(1.0, 1.0, 1.0, if i % 5 == 0 { 0.7 } else { 1.0 }));
        let entity = world.spawn();
        world.add_component(entity, renderer);
        world.add_component(
            entity,
            acacia_ecs::Transform2D::identity()
                .with_local_position(position.to_script())
                .to_world(),
        );
        if i % 2 == 0 {
            world.add_component(entity, YSort);
        }
        if params.update_subset && i % 20 == 0 {
            moving.push(entity);
        }
    }

    if params.interpolated_bodies > 0 {
        let mut fixed = FixedTimestep::with_fixed_delta(1.0 / 60.0);
        fixed.accumulator = fixed.fixed_delta_secs * 0.25;
        world.insert_resource(fixed);
        for b in 0..params.interpolated_bodies {
            let pos = Vec2::new(((b % 10) as f32 - 4.5) * 64.0, ((b / 10) as f32 - 4.5) * 64.0);
            let prev = acacia_ecs::engine::world_transform_2d(pos - Vec2::new(4.0, 2.0), 0.0, Vec2::ONE);
            let curr = acacia_ecs::engine::world_transform_2d(pos, 0.0, Vec2::ONE);
            let body: Entity = world.spawn();
            world.add_component(body, Transform2D::identity().with_local_position(pos.to_script()));
            world.add_component(body, curr);
            world.add_component(body, BenchInterpBody2D);
            world.add_component(body, BenchPrevPose2D(prev));

            let child_local = Transform2D::identity().with_local_position(Vector2::new(0.0, 16.0));
            let child = world.spawn();
            world.add_component(
                child,
                acacia_render2d::engine::sprite_renderer_from_handle(sprites[(b % params.atlases) as usize].clone()),
            );
            world.add_component(child, child_local);
            world.add_component(child, curr.combined_with_local(&child_local));
            world.set_parent(child, body);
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
            ("render2d.sprites.update.aa.interpolated-1", AA_UPDATE_INTERP_1),
            ("render2d.sprites.update.aa.interpolated-100", AA_UPDATE_INTERP_100),
            ("render2d.sprites.cpu-paths.aa.interpolated-1", AA_CPU_PATHS_INTERP_1),
            (
                "render2d.sprites.cpu-paths.aa.interpolated-100",
                AA_CPU_PATHS_INTERP_100
            ),
        ],
        |case_group: &mut BenchmarkGroup<'_, Instructions>, params: &CaseParams| {
            case_group.throughput(Throughput::Elements(u64::from(
                params.sprites + params.interpolated_bodies,
            )));
        },
        |b, &params| {
            let mut fixture = fixture(params, gpu);
            b.iter_custom(|iterations| {
                for _ in 0..iterations {
                    fixture.pan();
                    if params.update_subset {
                        fixture.move_subset();
                    }
                    if params.interpolated_bodies > 0 {
                        fixture.advance_overstep();
                    }
                    Instructions.start();
                    black_box(fixture.prepare());
                    if params.include_cpu_paths {
                        black_box(fixture.run_cpu_paths());
                    }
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
    acacia_benchmark_support::record_context(
        "gpu-adapter",
        &acacia_gpu::test_helpers::GpuFacts::from_device(&gpu).evidence_line(),
    );
    bench_sprite_prep(c, &gpu);
    gpu.poll_and_destroy().expect("destroy benchmark GPU after completion");
}

acacia_benchmark_support::instruction_group!(benches, benchmark_suite);
criterion_main!(benches);
