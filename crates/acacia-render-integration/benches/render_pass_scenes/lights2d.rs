//! The sprites of [`sprite_scene`](super::effects::sprite_scene) under 2D lights.

use acacia_core::Vector2;
use acacia_core::engine::ToScript;
use std::collections::BTreeSet;

use acacia_app::App;
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_light2d::{LightBuffer2D, LightPlugin2D, PointLight2D, ShadowCaster, ShadowPreparedFrame};
use acacia_render::FrameTarget;
use glam::Vec2;

use super::effects::{sprite_scene, sprite_scene_with};
use super::{HEIGHT, WIDTH, frame_passes, start_timing};

/// The sprites of the scenes, as many as an AA game draws, and their atlases.
const SPRITES: u32 = 10_000;
const ATLASES: u32 = 16;
/// The frames that build every pipeline and fill every buffer.
const WARM_FRAMES: usize = 4;
/// The sum of the intensities of a scene's lights.
const LIGHT: f32 = 64.0;
/// The atlases of the sprites in view, each of one colour of its own.
const COLOURS_IN_VIEW: usize = 4;
/// The most lights that cast shadows at once.
const SHADOWED: usize = acacia_light2d::frame_prep::SHADOW_LIGHT_SOFT_CAP;

/// What lights the sprites.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Lights {
    /// The app has no 2D lighting: the sprites draw straight to the view.
    None,
    /// Point lights in a square grid across the view, which nothing shadows.
    Points(usize),
    /// As many point lights, each among four boxes that cast its shadows.
    Shadowed(usize),
}

/// The sprites under `lights`, timed and warm. Fails unless the last frame
/// rendered and its picture shows the sprites, their lights and the shadows.
pub(crate) fn lit_scene(gpu: &GpuDevice, lights: Lights) -> App {
    let (count, shadowed) = match lights {
        Lights::None => {
            let mut app = sprite_scene(gpu, SPRITES, ATLASES);
            warm_up(&mut app, gpu);
            let colours: BTreeSet<[u8; 4]> = picture(&app, gpu).as_chunks::<4>().0.iter().copied().collect();
            assert!(
                colours.len() >= COLOURS_IN_VIEW,
                "a view without its sprites has one colour, this one has {}",
                colours.len()
            );
            return app;
        }
        Lights::Points(count) => (count, false),
        Lights::Shadowed(count) => (count, true),
    };
    let mut app = sprite_scene_with(gpu, SPRITES, ATLASES, |app| {
        app.add_plugin(LightPlugin2D);
    });
    spawn_lights(&mut app, count, shadowed);
    warm_up(&mut app, gpu);
    assert_eq!(app.world.resource::<LightBuffer2D>().count as usize, count);
    let slots = app.world.resource::<ShadowPreparedFrame>().light_slots.len();
    let light = mean_light(&app, gpu);
    if shadowed {
        assert_eq!(slots, count.min(SHADOWED));
        let open = mean_light(&lit_scene(gpu, Lights::Points(count)), gpu);
        assert!(light < open * 0.99, "the boxes shadow nothing: {light} of {open}");
    } else {
        assert_eq!(slots, 0);
        // A view that no light reaches draws its sprites in full, and one
        // that the light pass loses is black.
        let unlit = mean_light(&lit_scene(gpu, Lights::None), gpu);
        assert!(
            light > unlit * 0.05 && light < unlit * 0.5,
            "the view does not show its lights: {light}, unlit {unlit}"
        );
    }
    app
}

fn warm_up(app: &mut App, gpu: &GpuDevice) {
    start_timing(app, gpu);
    for _ in 0..WARM_FRAMES {
        frame_passes(app, gpu);
    }
}

fn spawn_lights(app: &mut App, count: usize, shadowed: bool) {
    let side = count.isqrt();
    assert_eq!(side * side, count, "the lights fill a square grid");
    let place = |app: &mut App, position| {
        let entity = app.world.spawn();
        app.world.add_component(
            entity,
            acacia_ecs::Transform2D::identity()
                .with_local_position(position)
                .to_world(),
        );
        entity
    };
    for index in 0..count {
        let cell = Vec2::new((index % side) as f32, (index / side) as f32) + 0.5;
        let position = (cell / side as f32 - 0.5) * Vec2::new(WIDTH as f32, HEIGHT as f32);
        let light = place(app, position.to_script());
        app.world.add_component(
            light,
            PointLight2D::default()
                .with_radius(300.0)
                .and_then(|light| light.with_intensity(LIGHT / count as f32))
                .expect("the light's values are valid"),
        );
        if shadowed {
            for way in [Vec2::X, Vec2::Y, Vec2::NEG_X, Vec2::NEG_Y] {
                let caster = place(app, (position + way * 60.0).to_script());
                app.world.add_component(
                    caster,
                    ShadowCaster::default()
                        .with_shape(vec![
                            Vector2::new(-20.0, -20.0),
                            Vector2::new(20.0, -20.0),
                            Vector2::new(20.0, 20.0),
                            Vector2::new(-20.0, 20.0),
                        ])
                        .expect("shadow caster vertices are finite"),
                );
            }
        }
    }
}

/// The pixels of the last frame, which must have rendered.
fn picture(app: &App, gpu: &GpuDevice) -> Vec<u8> {
    let target = app.world.resource::<FrameTarget>();
    target.render_result().expect("the frame renders");
    let textures = app.world.resource::<TextureStore>();
    let texture = textures.texture(target.texture).expect("the frame has a target");
    pollster::block_on(acacia_gpu::read_texture_rgba8(
        gpu,
        texture,
        target.width,
        target.height,
    ))
}

/// The mean of the last frame's colours, of 255 steps.
fn mean_light(app: &App, gpu: &GpuDevice) -> f64 {
    let picture = picture(app, gpu);
    let pixels = picture.as_chunks::<4>().0;
    let sum: u64 = pixels
        .iter()
        .flat_map(|pixel| &pixel[..3])
        .map(|&step| u64::from(step))
        .sum();
    sum as f64 / (pixels.len() * 3) as f64
}
