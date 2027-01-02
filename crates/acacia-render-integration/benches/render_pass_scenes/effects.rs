use super::{
    App, AssetId, AssetRef, AssetServer, BufferDataLayout, Camera2D, CpuParticleSystem3D, EmitterShapeDesc, Entity,
    Extent3d, FrameExecution, FrameTargetDescriptor, GpuDevice, HEIGHT, Handle, IVec2, LineRenderer, Origin3d,
    ParticleEffect, ParticlePlugin3D, ParticleRenderPlugin3D, ParticleValue, Rect, RectInt, RenderMode,
    SimulationSpace, SortLayer, SortMode, SortOrder, Sprite, TextureAspect, TextureDescriptor, TextureDimension,
    TextureFormat, TextureStore, TextureUsages, TileCell2D, TileData2D, TileDef2D, Tilemap2D, TilemapProjection, Time,
    UVec2, Vec2, WIDTH, WorldTransform2D, YSort, base_app, base_app_with, loaded,
};
use acacia_core::engine::ToScript;
use acacia_core::{Vector2, Vector2Int, Vector3};
use acacia_tilemap::engine::tilemap2d::Tilemap2DHandles;

/// Side of the tile atlas, in pixels.
const TILE_ATLAS: u32 = 256;

/// `layers` tilemaps of `side` by `side` cells, every cell holding a tile,
/// seen whole-screen by a 2D camera at the middle of the map, one pixel to
/// a unit. Orthogonal cells are 16 pixels square; isometric ones 32 by 16.
pub(crate) fn tilemap_scene(gpu: &GpuDevice, side: u32, layers: u32, iso: bool) -> App {
    let target = FrameTargetDescriptor::game_view(WIDTH, HEIGHT).with_usage(TextureUsages::COPY_SRC);
    let (mut app, camera3d) = base_app(gpu, target);
    assert!(app.world.despawn(camera3d));
    let (projection, tile) = if iso {
        (TilemapProjection::Isometric, UVec2::new(32, 16))
    } else {
        (TilemapProjection::Orthogonal, UVec2::splat(16))
    };
    let mut textures = app.world.resource_mut::<TextureStore>();
    let texture = textures.create(
        gpu,
        &TextureDescriptor::new(
            Extent3d {
                width: TILE_ATLAS,
                height: TILE_ATLAS,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            TextureFormat::Rgba8UnormSrgb,
            TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        )
        .with_label("render_pass_tile_atlas"),
    );
    let texels: Vec<u8> = (0..TILE_ATLAS * TILE_ATLAS)
        .flat_map(|texel| [(texel % TILE_ATLAS) as u8, (texel / TILE_ATLAS) as u8, 128, 255])
        .collect();
    gpu.write_texture(
        acacia_gpu::api::TexelCopyTextureInfo {
            texture: textures.texture(texture).unwrap(),
            mip_level: 0,
            origin: Origin3d::default(),
            aspect: TextureAspect::All,
        },
        &texels,
        BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(TILE_ATLAS * 4),
            rows_per_image: Some(TILE_ATLAS),
        },
        Extent3d {
            width: TILE_ATLAS,
            height: TILE_ATLAS,
            depth_or_array_layers: 1,
        },
    )
    .unwrap();
    let columns = TILE_ATLAS / tile.x;
    let tiles = columns * (TILE_ATLAS / tile.y);
    let tileset = loaded(acacia_tilemap::engine::tilemap2d::new_tileset_2d(
        loaded(acacia_render2d::engine::texture_atlas_from_data(
            acacia_render2d::engine::TextureAtlasData {
                gpu_texture: Some(texture),
                width: TILE_ATLAS,
                height: TILE_ATLAS,
                ..Default::default()
            },
        )),
        tile,
        (0..tiles)
            .map(|index| {
                let min = (UVec2::new(index % columns, index / columns) * tile).as_vec2();
                TileDef2D::from_rect(Rect::from_min_max(min.to_script(), (min + tile.as_vec2()).to_script()))
            })
            .collect(),
    ));

    let middle = IVec2::splat(side as i32 / 2);
    let centre = Tilemap2D::default()
        .with_tileset_handle(tileset.clone())
        .with_tile_data_handle(Handle::new(AssetId::new()))
        .with_projection(projection)
        .tile_to_local(middle.to_script(), &tileset.get().expect("the tileset is loaded"), 1.0);
    let camera = app.world.spawn();
    app.world.add_component(camera, Camera2D::default());
    app.world.add_component(
        camera,
        acacia_ecs::Transform2D::identity()
            .with_local_position(centre)
            .to_world(),
    );

    app.world.register_component::<Tilemap2D>("Tilemap2D");
    for layer in 0..layers {
        let cells = (0..side * side)
            .map(|cell| TileCell2D::new((cell * 7 + layer * 13) % tiles))
            .collect();
        let tilemap = Tilemap2D::default()
            .with_tileset_handle(tileset.clone())
            .with_tile_data_handle(Handle::new(AssetId::new()))
            .with_cells(
                TileData2D::new(
                    RectInt::new(Vector2Int::ZERO, IVec2::splat(side as i32).to_script()),
                    cells,
                )
                .unwrap(),
            )
            .with_sort_order(SortOrder::new(layer as i16))
            .with_projection(projection);
        let entity = app.world.spawn();
        app.world.add_component(entity, tilemap);
        app.world.add_component(entity, WorldTransform2D::default());
    }
    app
}

/// The points of each line of [`line_scene`].
const LINE_POINTS: usize = 64;

/// `count` waving lines of [`LINE_POINTS`] points, each about a pixel wide,
/// stacked from the bottom of the view to its top.
pub(crate) fn line_scene(gpu: &GpuDevice, count: usize) -> App {
    let (mut app, _) = base_app(gpu, FrameTargetDescriptor::game_view(WIDTH, HEIGHT));
    for index in 0..count {
        let row = index as f32 / count as f32;
        let points = (0..LINE_POINTS)
            .map(|point| {
                let along = point as f32 / (LINE_POINTS - 1) as f32;
                let wave = 0.1 * (40.0 * along + 7.0 * row).sin();
                Vector3::new(10.0 * along - 5.0, 5.0 * row - 2.5 + wave, 10.0)
            })
            .collect();
        let line = app.world.spawn();
        app.world.add_component(
            line,
            LineRenderer::default()
                .with_positions(points)
                .unwrap()
                .with_start_width(0.01)
                .unwrap()
                .with_end_width(0.01)
                .unwrap(),
        );
    }
    app
}

/// The particles an indie, an AA or an AAA game draws at once: its CPU
/// emitters and the particles each holds. Trails hold a quarter as many.
#[derive(Clone, Copy)]
pub(crate) struct ParticleScale {
    pub(crate) emitters: u32,
    pub(crate) particles: u32,
}

pub(crate) const PARTICLES_INDIE: ParticleScale = ParticleScale {
    emitters: 8,
    particles: 256,
};
pub(crate) const PARTICLES_AA: ParticleScale = ParticleScale {
    emitters: 32,
    particles: 1024,
};
/// Just under the default global budget of 100,000 particles.
pub(crate) const PARTICLES_AAA: ParticleScale = ParticleScale {
    emitters: 64,
    particles: 1536,
};

/// Seconds a particle lives. The emitters spawn at the rate that keeps them
/// full.
const PARTICLE_LIFETIME: f32 = 2.0;
/// The fixed step that fills the particle scenes, so every run draws the
/// same particles.
const PARTICLE_STEP: f32 = 1.0 / 30.0;

/// A looping spray of `particles` from a unit sphere: sorted billboards, or
/// unsorted half-second trails.
fn particle_effect(particles: u32, trail: bool) -> ParticleEffect {
    let mut effect = ParticleEffect::default();
    acacia_vfx::engine::effect::lifecycle_mut(&mut effect).max_particles = particles;
    acacia_vfx::engine::effect::lifecycle_mut(&mut effect).looping = true;
    acacia_vfx::engine::effect::lifecycle_mut(&mut effect).simulation_space = SimulationSpace::World;
    acacia_vfx::engine::effect::emission_mut(&mut effect).rate_over_time =
        ParticleValue::constant(particles as f32 / PARTICLE_LIFETIME);
    *acacia_vfx::engine::effect::shape_mut(&mut effect) = EmitterShapeDesc::Sphere { radius: 1.0 };
    acacia_vfx::engine::effect::initial_mut(&mut effect).lifetime = ParticleValue::constant(PARTICLE_LIFETIME);
    acacia_vfx::engine::effect::initial_mut(&mut effect).speed = ParticleValue::constant(1.0);
    acacia_vfx::engine::effect::initial_mut(&mut effect).size = ParticleValue::constant(0.3);
    if trail {
        acacia_vfx::engine::effect::render_mut(&mut effect).mode = RenderMode::Trail;
        acacia_vfx::engine::effect::render_mut(&mut effect).trail.lifetime = 0.5;
    } else {
        acacia_vfx::engine::effect::render_mut(&mut effect).sort = SortMode::ByDistance;
    }
    effect
}

/// [`base_app`] with `scale`'s CPU emitters on a grid 25 units in front of
/// the camera, drawing sorted billboards or, with `trail`, trails. Returns
/// once every emitter is full, its buffers exist, and its draw pipelines are
/// compiled.
pub(crate) fn particle_scene(gpu: &GpuDevice, scale: ParticleScale, trail: bool) -> App {
    particle_scene_with_warmup(gpu, scale, trail, true)
}

#[allow(dead_code, reason = "only async pipeline compilation tests leave pipelines unwarmed")]
pub(crate) fn particle_scene_unwarmed(gpu: &GpuDevice, scale: ParticleScale, trail: bool) -> App {
    particle_scene_with_warmup(gpu, scale, trail, false)
}

fn particle_scene_with_warmup(gpu: &GpuDevice, scale: ParticleScale, trail: bool, warm_pipelines: bool) -> App {
    let (mut app, _) = base_app(
        gpu,
        FrameTargetDescriptor::game_view(WIDTH, HEIGHT).with_debug_readback(),
    );
    app.add_plugin(ParticlePlugin3D);
    app.add_plugin(ParticleRenderPlugin3D);
    let particles = if trail { scale.particles / 4 } else { scale.particles };
    let effect = acacia_binary::to_value(particle_effect(particles, trail)).expect("the effect serializes");
    let id = AssetId::new();
    app.world
        .resource_mut::<AssetServer>()
        .load_from_bytes::<ParticleEffect>(
            id,
            &acacia_binary::binary_value::encode(&effect).expect("the effect encodes"),
        );
    let side = (scale.emitters as f32).sqrt().ceil() as u32;
    let spacing = 24.0 / side as f32;
    let emitters: Vec<Entity> = (0..scale.emitters)
        .map(|index| {
            let mut emitter = CpuParticleSystem3D::from_ref(AssetRef::new(id));
            emitter.set_seed(u64::from(index));
            let cell = Vec2::new((index % side) as f32, (index / side) as f32) + 0.5;
            let entity = app.world.spawn();
            app.world.add_component(entity, emitter);
            app.world.add_component(
                entity,
                acacia_ecs::Transform3D::identity()
                    .with_local_position((cell * spacing - 12.0).extend(25.0).to_script())
                    .to_world(),
            );
            entity
        })
        .collect();
    let steps = (PARTICLE_LIFETIME / PARTICLE_STEP) as usize + 15;
    for _ in 0..steps {
        acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>())
            .advance_seconds_before_schedule(PARTICLE_STEP);
        app.run_frame(FrameExecution::UpdateOnly);
    }
    let live: u32 = emitters
        .iter()
        .map(|&entity| {
            app.world
                .get_component::<CpuParticleSystem3D>(entity)
                .expect("the emitter exists")
                .particle_count()
        })
        .sum();
    assert!(
        live >= scale.emitters * particles * 9 / 10,
        "the particle scene must fill its emitters, holds {live}"
    );
    // The first draws create the buffers the later frames reuse; benchmarks
    // warm the draw pipelines so `vfx_billboard` never times an unbuilt pass.
    let mut run_setup = || {
        for _ in 0..2 {
            app.run_frame(FrameExecution::RenderOnly);
            gpu.poll_wait().expect("the particle draw completes");
        }
    };
    if warm_pipelines {
        gpu.pipeline_cache().warmup(run_setup);
    } else {
        run_setup();
    }
    app
}

/// Side of a sprite benchmark atlas, in pixels.
const SPRITE_ATLAS: u32 = 64;

/// `count` sprites across `atlases` atlases, a quarter inside the 1080p view
/// and the rest outside, half with `YSort`, seen by a 2D camera at the origin.
pub(crate) fn sprite_scene(gpu: &GpuDevice, count: u32, atlases: u32) -> App {
    sprite_scene_with(gpu, count, atlases, |_| {})
}

/// [`sprite_scene`] in an app with the plugins `extend` adds.
pub(super) fn sprite_scene_with(gpu: &GpuDevice, count: u32, atlases: u32, extend: impl FnOnce(&mut App)) -> App {
    let target = FrameTargetDescriptor::game_view(WIDTH, HEIGHT).with_usage(TextureUsages::COPY_SRC);
    let (mut app, camera3d) = base_app_with(gpu, target, extend);
    assert!(app.world.despawn(camera3d));

    let camera = app.world.spawn();
    app.world.add_component(camera, Camera2D::default());
    app.world.add_component(camera, WorldTransform2D::default());

    let mut atlas_handles = Vec::with_capacity(atlases as usize);
    for atlas_idx in 0..atlases {
        let texture = {
            let mut textures = app.world.resource_mut::<TextureStore>();
            textures.create(
                gpu,
                &TextureDescriptor::new(
                    Extent3d {
                        width: SPRITE_ATLAS,
                        height: SPRITE_ATLAS,
                        depth_or_array_layers: 1,
                    },
                    TextureDimension::D2,
                    TextureFormat::Rgba8UnormSrgb,
                    TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
                )
                .with_label("render_pass_sprite_atlas"),
            )
        };
        let r = 64 + ((atlas_idx * 47) % 192) as u8;
        let g = 64 + ((atlas_idx * 97) % 192) as u8;
        let b = 96 + ((atlas_idx * 53) % 160) as u8;
        let texels: Vec<u8> = [r, g, b, 255].repeat((SPRITE_ATLAS * SPRITE_ATLAS) as usize);
        let textures = app.world.resource::<TextureStore>();
        gpu.write_texture(
            acacia_gpu::api::TexelCopyTextureInfo {
                texture: textures.texture(texture).unwrap(),
                mip_level: 0,
                origin: Origin3d::default(),
                aspect: TextureAspect::All,
            },
            &texels,
            BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(SPRITE_ATLAS * 4),
                rows_per_image: Some(SPRITE_ATLAS),
            },
            Extent3d {
                width: SPRITE_ATLAS,
                height: SPRITE_ATLAS,
                depth_or_array_layers: 1,
            },
        )
        .unwrap();
        drop(textures);
        atlas_handles.push(loaded(acacia_render2d::engine::texture_atlas_from_data(
            acacia_render2d::engine::TextureAtlasData {
                gpu_texture: Some(texture),
                width: SPRITE_ATLAS,
                height: SPRITE_ATLAS,
                ..Default::default()
            },
        )));
    }

    let sprites: Vec<Handle<Sprite>> = atlas_handles
        .into_iter()
        .map(|atlas| {
            loaded(acacia_render2d::engine::sprite_from_atlas(
                atlas,
                Rect::from_min_max(Vector2::ZERO, Vector2::splat(SPRITE_ATLAS as f32)),
                Vec2::splat(0.5),
                1.0,
            ))
        })
        .collect();

    let mut state = 0x9E37_79B9_7F4A_7C15_u64 ^ u64::from(count);
    let mut next_unit = || -> f32 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state & 0xFFFF) as f32 / 65535.0
    };

    for i in 0..count {
        let position = if i == 0 {
            Vec2::ZERO
        } else if i % 4 == 0 {
            Vec2::new((next_unit() * 2.0 - 1.0) * 900.0, (next_unit() * 2.0 - 1.0) * 500.0)
        } else {
            Vec2::new(2000.0 + next_unit() * 6000.0, (next_unit() * 2.0 - 1.0) * 4000.0)
        };
        let sprite = sprites[(i % atlases) as usize].clone();
        let renderer = acacia_render2d::engine::sprite_renderer_from_handle(sprite)
            .with_sort_layer(SortLayer::new((i % 2) as u8))
            .with_sort_order(SortOrder::new(((i % 4) as i16) - 1));
        let entity = app.world.spawn();
        app.world.add_component(entity, renderer);
        app.world.add_component(
            entity,
            acacia_ecs::Transform2D::identity()
                .with_local_position(position.to_script())
                .to_world(),
        );
        if i % 2 == 0 {
            app.world.add_component(entity, YSort);
        }
    }
    app
}
