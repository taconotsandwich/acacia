//! The player the whole-game benchmarks run: the player's own plugin
//! assembly, on a shader library baked as a build of the game bakes it.

use std::path::Path;
use std::sync::Arc;
use std::{env, fs};

use acacia_app::{App, ControlledClock, DefaultPlugins};
use acacia_core::ShaderBackend;
use acacia_gpu::GpuDevice;
use acacia_render::{FrameTarget, FrameTargetDescriptor};
use acacia_runtime::{OffscreenScreen, PlayerComposition, PlayerGraphics, PlayerOutput};
use acacia_shader::ShaderLibrary;

#[path = "../../tests/integration/package_shaders.rs"]
mod package_shaders;

const WIDTH: u32 = 1280;
const HEIGHT: u32 = 720;
const STEP: f32 = 1.0 / 60.0;

pub const PACKAGES_2D: &[&str] = &["acacia-core", "acacia-window", "acacia-rendering", "acacia-rendering2d"];
pub const PACKAGES_3D: &[&str] = &[
    "acacia-core",
    "acacia-window",
    "acacia-rendering",
    "acacia-post",
    "acacia-rendering3d",
];
pub const PACKAGES_ANIMATED_3D: &[&str] = &[
    "acacia-core",
    "acacia-window",
    "acacia-rendering",
    "acacia-post",
    "acacia-rendering3d",
    "acacia-animation3d",
];

/// Bake the shaders a build of a game with `packages` would pack.
pub fn bake_shaders<'a>(packages: impl IntoIterator<Item = &'a str>, destination: &Path) {
    let packages: Vec<_> = packages.into_iter().collect();
    let registries = acacia_shader_aot::player_shader_registries(&package_shaders::registry().groups, &packages);
    let backends = ShaderBackend::tool_backends_for_target_os(env::consts::OS);
    let library = acacia_shader_aot::build_shader_library(&registries, &backends).expect("the engine shaders bake");
    fs::create_dir_all(destination).expect("create the fixture directory");
    fs::write(
        destination.join("shaders.acsl"),
        library.encode().expect("the shader library encodes"),
    )
    .expect("write the shader library");
}

/// The shaders `bake_shaders` left in `directory`.
pub fn baked_shaders(directory: &Path) -> Arc<ShaderLibrary> {
    let library = fs::read(directory.join("shaders.acsl")).expect("read the prepared shader library");
    Arc::new(ShaderLibrary::decode(&library).expect("the prepared shader library decodes"))
}

/// The graphics device of the benchmark, which waits for its pipelines so
/// every frame draws all of its world.
pub fn open_gpu() -> GpuDevice {
    GpuDevice::new_with_config(&acacia_gpu_test_support::gpu_test_graphics_config())
        .expect("open the benchmark's graphics device")
        .with_pipeline_waiting(true)
}

/// A player of `packages` that draws into a target its host reads back.
pub fn offscreen(name: &str, packages: &[&str], gpu: &GpuDevice, shaders: &Arc<ShaderLibrary>) -> App {
    let output = PlayerOutput::Offscreen(OffscreenScreen {
        width: WIDTH,
        height: HEIGHT,
        scale_factor: 1.0,
        focused: true,
    });
    let graphics = PlayerGraphics::Device {
        device: gpu.clone(),
        shaders: shaders.clone(),
    };
    let mut app = assemble(name, packages, output, graphics);
    let target = FrameTargetDescriptor::game_view(WIDTH, HEIGHT)
        .with_debug_readback()
        .create(gpu, &mut app.world.resource_mut::<acacia_gpu::TextureStore>());
    app.add_resource(target);
    app
}

/// The player of `packages` with `output`, as the runtime puts it together.
pub fn assemble(name: &str, packages: &[&str], output: PlayerOutput, graphics: PlayerGraphics) -> App {
    let composition = PlayerComposition::new(
        packages.iter().map(|&package| package.to_owned()).collect(),
        acacia_loader::RendererManifest::default(),
        output,
    );
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    composition
        .add_plugins(&mut app, graphics)
        .expect("the player's plugins assemble");
    composition.apply_window_settings(&mut app, name);
    composition
        .apply_renderers(&mut app)
        .expect("the player's camera renderers assemble");
    app
}

/// Put `app` on a clock that steps the same for every frame.
pub fn step_evenly(app: &mut App) -> ControlledClock {
    let clock = ControlledClock {
        frame_delta: STEP,
        fixed_delta: Some(STEP),
    };
    acacia_runtime::apply_controlled_clock(app, clock).expect("the clock's step is valid");
    clock
}

/// Refuse a picture the game did not draw. The background of every world is
/// a colour of its own, so a target nothing wrote to differs from it.
/// `populated` is whether the world holds anything the camera draws.
pub fn assert_drawn(name: &str, populated: bool, gpu: &GpuDevice, app: &App) {
    let target = app.world.resource::<FrameTarget>();
    let textures = app.world.resource::<acacia_gpu::TextureStore>();
    let texture = textures
        .texture(target.texture)
        .expect("the frame target has a texture");
    let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(gpu, texture, WIDTH, HEIGHT));
    let background = &pixels[..3];
    assert!(
        background[0] < background[1] && background[1] < background[2],
        "{name}: the camera's background is missing, found {background:?}"
    );
    let covered = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel.iter().zip(background).any(|(a, b)| a.abs_diff(*b) > 16))
        .count() as f64
        / f64::from(WIDTH * HEIGHT);
    let expected = if populated { 0.1..=0.9 } else { 0.0..=0.0 };
    assert!(
        expected.contains(&covered),
        "{name}: the world covers {covered} of the picture, expected {expected:?}"
    );
}
