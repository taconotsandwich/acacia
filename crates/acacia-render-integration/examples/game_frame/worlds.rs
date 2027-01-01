//! The worlds whose frames are measured. Their objects stand in a grid inside
//! the view. They all turn in every frame, so each frame moves transforms and
//! uploads instances the way a running game does, except in the world at rest,
//! whose frames cost what the engine does for objects nothing touches.

use acacia_core::engine::ToScript;
use std::f32::consts::FRAC_PI_3;

use acacia_app::{App, Time};
use acacia_core::{Asset, AssetId, Color, Entity, Rect, Vector2};
use acacia_ecs::{Phase, Transform2D, Transform3D};
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_light3d::DirectionalLight3D;
use acacia_loader::Handle;
use acacia_material::{MaterialStore, PbrMaterial};
use acacia_render::CameraClearMode;
use acacia_render2d::engine::{TextureAtlasData, texture_atlas_from_data};
use acacia_render2d::{Camera2D, DEFAULT_PIXELS_PER_UNIT, Sprite, SpriteRenderer};
use acacia_render3d::{Camera3D, CameraLens, MaterialId, MeshRenderer};
use acacia_rhi::{BufferDataLayout, Extent3d, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages};
use glam::{Quat, Vec2, Vec3};

/// Told apart from the zeroes of a texture nothing drew to by its order: more
/// green than red, and more blue than green.
const BACKGROUND: [f32; 4] = [0.08, 0.16, 0.32, 1.0];

const COLUMNS: u32 = 40;
const ROWS: u32 = 25;
/// The atlases the sprites and the materials the meshes are spread over.
const LOOKS: u32 = 4;
/// Side of a sprite, and of the atlas that holds it, in pixels.
const SPRITE: u32 = 24;

pub fn empty_2d(app: &mut App) {
    let camera = app.world.spawn();
    app.world
        .add_component(camera, Camera2D::default().with_background_color(BACKGROUND));
    place_2d(app, camera, Transform2D::identity());
}

/// A camera and a sun that casts shadows, with nothing to light.
pub fn empty_3d(app: &mut App) {
    let camera = app.world.spawn();
    app.world.add_component(
        camera,
        Camera3D::default()
            .with_clear_mode(CameraClearMode::SolidColor)
            .with_clear_color(BACKGROUND)
            .with_lens(CameraLens {
                field_of_view: FRAC_PI_3,
                ..CameraLens::default()
            }),
    );
    place_3d(app, camera, Transform3D::identity());
    let sun = app.world.spawn();
    app.world.add_component(sun, DirectionalLight3D::default());
    place_3d(
        app,
        sun,
        Transform3D::identity().with_local_rotation(Quat::from_rotation_x(0.6).to_script()),
    );
}

pub fn sprites(app: &mut App, gpu: &GpuDevice) {
    empty_2d(app);
    let sprites: Vec<_> = (0..LOOKS).map(|look| loaded(sprite(app, gpu, look))).collect();
    let spacing = Vec2::new(30.0, 27.0) / DEFAULT_PIXELS_PER_UNIT;
    let entities = grid()
        .map(|(cell, look)| {
            let entity = app.world.spawn();
            app.world.add_component(
                entity,
                acacia_render2d::engine::sprite_renderer_from_handle(sprites[look].clone()),
            );
            place_2d(
                app,
                entity,
                Transform2D::identity().with_local_position((cell * spacing).to_script()),
            );
            entity
        })
        .collect();
    turn(app, entities, |transform: &mut Transform2D, angle| {
        transform.set_local_rotation(angle);
    });
}

pub fn meshes(app: &mut App) {
    let entities = meshes_at_rest(app);
    turn(app, entities, |transform: &mut Transform3D, angle| {
        transform.set_local_rotation(Quat::from_axis_angle(Vec3::ONE.normalize(), angle).to_script());
    });
}

/// The world of [`meshes`] with nothing that turns them. Returns the meshes.
pub fn meshes_at_rest(app: &mut App) -> Vec<Entity> {
    empty_3d(app);
    let mesh = loaded(acacia_mesh::primitives::cube_mesh());
    let materials: Vec<_> = (0..LOOKS)
        .map(|look| {
            let id = MaterialId(AssetId::new());
            let [r, g, b] = look_color(look).map(|channel| f32::from(channel) / 255.0);
            app.world
                .resource_mut::<MaterialStore>()
                .insert(id, PbrMaterial::default().with_base_color(Color::new(r, g, b, 1.0)));
            id
        })
        .collect();
    grid()
        .map(|(cell, look)| {
            let entity = app.world.spawn();
            app.world
                .add_component(entity, acacia_render3d::engine::mesh_filter_from_handle(mesh.clone()));
            app.world
                .add_component(entity, MeshRenderer::default().with_material(materials[look].into()));
            let position = (cell * 2.0).extend(50.0);
            place_3d(
                app,
                entity,
                Transform3D::identity().with_local_position(position.to_script()),
            );
            entity
        })
        .collect()
}

/// The cells of a grid centred on the origin, and which look each has.
fn grid() -> impl Iterator<Item = (Vec2, usize)> {
    let centre = Vec2::new((COLUMNS - 1) as f32, (ROWS - 1) as f32) / 2.0;
    (0..COLUMNS * ROWS).map(move |index| {
        let cell = Vec2::new((index % COLUMNS) as f32, (index / COLUMNS) as f32);
        (cell - centre, (index % LOOKS) as usize)
    })
}

fn look_color(look: u32) -> [u8; 3] {
    [[230, 90, 60], [240, 200, 70], [110, 200, 90], [220, 220, 220]][look as usize]
}

/// Turn `entities` by one radian a second of game time.
fn turn<T: acacia_ecs::Component>(app: &mut App, entities: Vec<Entity>, set: fn(&mut T, f32)) {
    app.add_exclusive_system(Phase::Update, move |world| {
        let angle = world.resource::<Time>().total_secs() as f32;
        for &entity in &entities {
            set(
                &mut *world
                    .get_component_mut::<T>(entity)
                    .expect("the object is in the world"),
                angle,
            );
        }
    });
}

fn place_2d(app: &mut App, entity: Entity, transform: Transform2D) {
    app.world.add_component(entity, transform);
    app.world.add_component(entity, transform.to_world());
}

fn place_3d(app: &mut App, entity: Entity, transform: Transform3D) {
    app.world.add_component(entity, transform);
    app.world.add_component(entity, transform.to_world());
}

fn loaded<T: Asset>(value: T) -> Handle<T> {
    let handle = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    acacia_loader::engine::handle_set_loaded(&handle, value);
    handle
}

fn sprite(app: &mut App, gpu: &GpuDevice, look: u32) -> Sprite {
    let size = Extent3d {
        width: SPRITE,
        height: SPRITE,
        depth_or_array_layers: 1,
    };
    let mut textures = app.world.resource_mut::<TextureStore>();
    let texture = textures.create(
        gpu,
        &TextureDescriptor::new(
            size,
            TextureDimension::D2,
            TextureFormat::Rgba8UnormSrgb,
            TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        )
        .with_label("game_frame_sprite"),
    );
    let [r, g, b] = look_color(look);
    textures
        .write(
            gpu,
            texture,
            &[r, g, b, 255].repeat((SPRITE * SPRITE) as usize),
            BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(SPRITE * 4),
                rows_per_image: Some(SPRITE),
            },
            size,
        )
        .expect("upload a sprite");
    let atlas = loaded(texture_atlas_from_data(TextureAtlasData {
        gpu_texture: Some(texture),
        width: SPRITE,
        height: SPRITE,
        ..Default::default()
    }));
    acacia_render2d::engine::sprite_from_atlas(
        atlas,
        Rect::from_min_max(Vector2::ZERO, Vector2::splat(SPRITE as f32)),
        Vec2::splat(0.5),
        DEFAULT_PIXELS_PER_UNIT,
    )
}
