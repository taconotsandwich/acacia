//! Authored surface materials drawn by the engine's own passes. A project
//! material whose shader supplies the surface of a built-in material draws
//! the frame that material draws, through every path, output and instance
//! mode the built-in material reaches.

mod composition;

use acacia_app::App;
use acacia_core::{AlphaMode, Color, Entity};
use acacia_ecs::IncludeInactive;
use acacia_gpu::GpuDevice;
use acacia_gpu_test_support::{gpu_or_skip, gpu_test_graphics_config};
use acacia_material::{Material, PbrMaterial, UnlitMaterial};
use acacia_render::{AcaciaRenderer, FrameTarget};
use acacia_render3d::{LodCrossfade, MaterialId, MeshRenderer};
use serde_json::{Value, json};

use super::emissive::glowing_blue;
use super::project_material::load_project_material;
use super::rendering_path::FORWARD;
#[cfg(feature = "acacia-environment3d")]
use super::surface_lighting::FOG;
use super::surface_lighting::{SUN, sun};
use super::{Extra, NO_EXTRA, Pixel, SIZE, fill_green, pixel, render, unlit_blue, world_space_app};

/// The surface of the built-in PBR material without textures, as its G-buffer
/// shader samples it.
const PBR_SURFACE: &str = r#"
struct Params {
    base_color: vec4<f32>,
    emissive_color: vec4<f32>,
    metallic: f32,
    roughness: f32,
    emissive_strength: f32,
    ior: f32,
    _acacia_alpha_cutoff: f32,
    _acacia_double_sided: u32,
};

@group(3) @binding(0)
var<uniform> material: Params;

fn sample_pbr_surface(input: VertexOutput) -> PbrSurface {
    var surface = pbr_surface_base(
        material.base_color * input.color,
        normalize(input.world_normal),
        saturate(material.metallic),
        max(material.roughness, 0.04),
        1.0,
        material.emissive_color.rgb * material.emissive_strength,
        f0_from_ior(material.ior),
        input.layer_mask,
    );
    surface.gi_index = input.gi_index;
    surface.lightmap_uv = input.lightmap_uv;
    surface.receive_shadows = select(1u, 0u, (input.instance_flags & INSTANCE_FLAG_NO_RECEIVE_SHADOWS) != 0u);
    return surface;
}
fn material_double_sided() -> bool { return material._acacia_double_sided != 0u; }
fn material_alpha_cutoff(input: VertexOutput) -> f32 { return material._acacia_alpha_cutoff; }
fn material_has_clearcoat() -> bool { return false; }
fn material_has_sheen() -> bool { return false; }
fn material_has_anisotropy() -> bool { return false; }
fn material_ior(input: VertexOutput) -> f32 { return material.ior; }
fn material_attenuation_color(input: VertexOutput) -> vec3<f32> { return vec3<f32>(1.0); }
fn material_attenuation_distance(input: VertexOutput) -> f32 { return 0.0; }
"#;

/// The surface of the built-in unlit material without a texture.
const UNLIT_SURFACE: &str = r#"
struct Params {
    base_color: vec4<f32>,
    _acacia_alpha_cutoff: f32,
    _acacia_double_sided: u32,
};

@group(3) @binding(0)
var<uniform> material: Params;

fn sample_unlit_surface(input: VertexOutput) -> vec4<f32> {
    return material.base_color * input.color;
}
fn material_alpha_cutoff(input: VertexOutput) -> f32 { return material._acacia_alpha_cutoff; }
"#;

/// A built-in material whose surface an authored shader reproduces.
trait Authored: Material + Clone {
    /// Load into `app` the project material whose shader draws this
    /// material's surface, with this material's values, and return it.
    fn load(&self, app: &mut App) -> MaterialId;
}

/// The surface state of a material instance.
fn surface(alpha_mode: AlphaMode, double_sided: bool) -> Value {
    json!({
        "alpha_mode": serde_json::to_value(alpha_mode).unwrap(),
        "double_sided": double_sided,
    })
}

impl Authored for PbrMaterial {
    fn load(&self, app: &mut App) -> MaterialId {
        let [red, green, blue] = self.emissive_color();
        let Color { r, g, b, a } = self.base_color();
        load_project_material(
            app,
            json!({
                "pbr": {},
                "properties": [
                    { "kind": "color", "name": "base_color" },
                    { "kind": "vec4", "name": "emissive_color" },
                    { "kind": "float", "name": "metallic" },
                    { "kind": "float", "name": "roughness" },
                    { "kind": "float", "name": "emissive_strength" },
                    { "kind": "float", "name": "ior" }
                ]
            }),
            json!({
                "surface": surface(self.alpha_mode(), self.double_sided()),
                "properties": {
                    "base_color": { "color": { "r": r, "g": g, "b": b, "a": a } },
                    "emissive_color": { "vec4": [red, green, blue, 0.0] },
                    "metallic": { "float": self.metallic() },
                    "roughness": { "float": self.roughness() },
                    "emissive_strength": { "float": self.emissive_strength() },
                    "ior": { "float": self.ior() }
                }
            }),
            PBR_SURFACE.to_string(),
        )
    }
}

impl Authored for UnlitMaterial {
    fn load(&self, app: &mut App) -> MaterialId {
        let Color { r, g, b, a } = self.base_color();
        load_project_material(
            app,
            json!({
                "unlit": {},
                "properties": [{ "kind": "color", "name": "base_color" }]
            }),
            json!({
                "surface": surface(self.alpha_mode(), self.double_sided()),
                "properties": { "base_color": { "color": { "r": r, "g": g, "b": b, "a": a } } }
            }),
            UNLIT_SURFACE.to_string(),
        )
    }
}

/// Which material draws the box.
#[derive(Clone, Copy, Debug)]
enum Drawn {
    Builtin,
    Authored,
}

/// How a test draws the [`world_space_app`]: at `samples` per pixel, with
/// what `extra` adds, with the features `disabled` turned off, and with what
/// `then` does once the box has its material.
#[derive(Clone, Copy)]
struct Scene {
    samples: u32,
    extra: Extra,
    disabled: &'static [&'static str],
    then: fn(&mut App),
}

/// The deferred path, without the world-space sprite behind the box.
const DEFERRED: Scene = Scene {
    samples: 1,
    extra: NO_EXTRA,
    disabled: &["acacia::world_sprites"],
    then: |_| {},
};

/// The unshadowed forward path, without the sprite.
const FORWARD_SCENE: Scene = Scene {
    extra: FORWARD,
    ..DEFERRED
};

/// The deferred path with the sprite.
const WITH_SPRITE: Scene = Scene {
    disabled: &[],
    ..DEFERRED
};

/// The forward path lit by the [`sun`].
const FORWARD_SUN: Extra = Extra {
    registries: &[],
    setup: |app| {
        (FORWARD.setup)(app);
        sun(app);
    },
};

/// Point every renderer at `material`.
fn retarget(app: &mut App, material: MaterialId) {
    app.world
        .for_each_component_mut::<MeshRenderer>(IncludeInactive, |_, renderer| {
            renderer.set_material(material);
        });
}

/// The entities with a renderer, and the material of each.
fn renderers(app: &App) -> Vec<(Entity, MaterialId)> {
    let mut renderers = Vec::new();
    app.world
        .for_each_component::<MeshRenderer>(IncludeInactive, |entity, renderer| {
            renderers.push((entity, renderer.material()));
        });
    renderers
}

/// The [`world_space_app`] of `scene`, its box drawn in `material` or in the
/// authored material of the same surface. Returns the app, its game view and
/// its Camera3D.
fn app_drawing<M: Authored>(gpu: &GpuDevice, scene: Scene, material: &M, drawn: Drawn) -> (App, FrameTarget, Entity) {
    let (mut app, target, camera, _) = world_space_app(gpu, scene.samples, material.clone(), scene.extra);
    if let Drawn::Authored = drawn {
        let authored = material.load(&mut app);
        retarget(&mut app, authored);
    }
    (scene.then)(&mut app);
    let mut pipeline = app.world.resource_mut::<AcaciaRenderer>();
    for &id in scene.disabled {
        pipeline.set_feature_enabled(id, false);
    }
    (app, target, camera)
}

/// The first frame of the app of [`app_drawing`].
fn frame<M: Authored>(gpu: &GpuDevice, scene: Scene, material: &M, drawn: Drawn) -> Vec<u8> {
    let (mut app, target, _) = app_drawing(gpu, scene, material, drawn);
    fill_green(&app, &target, gpu);
    render(&mut app, &target, gpu)
}

fn assert_same_frame(got: &[u8], want: &[u8], context: &str) {
    let differing: Vec<usize> = got
        .chunks(4)
        .zip(want.chunks(4))
        .enumerate()
        .filter(|(_, (got, want))| got != want)
        .map(|(index, _)| index)
        .collect();
    if let Some(&first) = differing.first() {
        let at = first * 4..first * 4 + 4;
        panic!(
            "{context}: {} pixels differ, the first at ({}, {}): got {:?}, want {:?}",
            differing.len(),
            first as u32 % SIZE,
            first as u32 / SIZE,
            &got[at.clone()],
            &want[at],
        );
    }
}

/// Check that the authored material of `material`'s surface draws the frame
/// `material` draws in `scene`, and return that frame.
fn check_same<M: Authored>(gpu: &GpuDevice, scene: Scene, material: &M, context: &str) -> Vec<u8> {
    let want = frame(gpu, scene, material, Drawn::Builtin);
    let got = frame(gpu, scene, material, Drawn::Authored);
    assert_same_frame(&got, &want, context);
    want
}

/// A rough, partly metallic surface the sun lights in its base color.
fn lit() -> PbrMaterial {
    PbrMaterial::default()
        .with_base_color(Color::new(0.6, 0.3, 0.2, 1.0))
        .with_metallic(0.25)
        .with_roughness(0.5)
}

#[test]
fn an_authored_pbr_surface_draws_as_the_pbr_material_on_every_path() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for (name, scene) in [("deferred", DEFERRED), ("forward", FORWARD_SCENE)] {
        let want = check_same(&gpu, scene, &glowing_blue(), name);
        assert!(Pixel::Bluish.matches(pixel(&want, 24)), "{name}");
    }
    let lit_scenes = [
        ("lit deferred", Scene { extra: SUN, ..DEFERRED }),
        (
            "lit forward",
            Scene {
                extra: FORWARD_SUN,
                ..DEFERRED
            },
        ),
    ];
    for (name, scene) in lit_scenes {
        let want = check_same(&gpu, scene, &lit(), name);
        let on_box = pixel(&want, 24);
        assert!(on_box[0] > on_box[2], "{name}: the sun lights the box: {on_box:?}");
    }
}

#[test]
fn an_authored_unlit_surface_draws_as_the_unlit_material_on_every_path() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let forward = Scene {
        extra: FORWARD,
        ..WITH_SPRITE
    };
    for (name, scene) in [("deferred", WITH_SPRITE), ("forward", forward)] {
        let want = check_same(&gpu, scene, &unlit_blue(), name);
        let want_pixels = [Pixel::Reddish, Pixel::Bluish, Pixel::ToneMappedWhite];
        for (x, expected) in [8, 24, 40].into_iter().zip(want_pixels) {
            assert!(expected.matches(pixel(&want, x)), "{name} at {x}");
        }
    }
}

/// Check that fog reaches the box `material` draws, and reaches the authored
/// material of its surface the same way.
#[cfg(feature = "acacia-environment3d")]
fn check_fogged<M: Authored>(gpu: &GpuDevice, material: &M, context: &str) {
    let clear = frame(gpu, DEFERRED, material, Drawn::Builtin);
    let fogged = Scene { extra: FOG, ..DEFERRED };
    let want = check_same(gpu, fogged, material, context);
    assert_ne!(pixel(&want, 24), pixel(&clear, 24), "{context}: fog must reach the box");
}

#[cfg(feature = "acacia-environment3d")]
#[test]
fn authored_surfaces_receive_the_same_media_and_fog() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for alpha_mode in [acacia_core::AlphaMode::Opaque, acacia_core::AlphaMode::Blend] {
        let unlit = unlit_blue().with_alpha_mode(alpha_mode);
        check_fogged(&gpu, &unlit, &format!("unlit {alpha_mode:?}"));
        let pbr = glowing_blue().with_alpha_mode(alpha_mode);
        check_fogged(&gpu, &pbr, &format!("PBR {alpha_mode:?}"));
    }
}

#[test]
fn authored_surfaces_draw_the_same_under_4x_multisampling() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for (name, scene) in [("deferred", DEFERRED), ("forward", FORWARD_SCENE)] {
        let scene = Scene { samples: 4, ..scene };
        check_same(&gpu, scene, &glowing_blue(), &format!("PBR {name}"));
    }
    let unlit = Scene {
        samples: 4,
        ..WITH_SPRITE
    };
    check_same(&gpu, unlit, &unlit_blue(), "unlit");
}

/// Put every renderer in the middle of an LOD crossfade.
fn crossfade(app: &mut App) {
    for (entity, _) in renderers(app) {
        app.world.add_component(entity, LodCrossfade(0.5));
    }
}

/// A device of its own, waiting for its pipelines, so its statistics count
/// only the pipelines of the test using it.
fn own_gpu() -> Option<GpuDevice> {
    gpu_or_skip(GpuDevice::new_with_config(&gpu_test_graphics_config())).map(|gpu| gpu.with_pipeline_waiting(true))
}

/// The crossfade variants of an authored surface draw as the PBR material's,
/// and a device of its own shows that they are the authored program's.
#[test]
fn an_authored_pbr_surface_crossfades_as_the_pbr_material() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for (name, scene) in [("deferred", DEFERRED), ("forward", FORWARD_SCENE)] {
        let crossfading = Scene {
            then: crossfade,
            ..scene
        };
        check_same(&gpu, crossfading, &glowing_blue(), name);
        let Some(own) = own_gpu() else {
            return;
        };
        let (mut app, target, _) = app_drawing(&own, scene, &glowing_blue(), Drawn::Authored);
        render(&mut app, &target, &own);
        let whole = own.pipeline_cache().statistics().render_builds;
        crossfade(&mut app);
        render(&mut app, &target, &own);
        assert!(
            own.pipeline_cache().statistics().render_builds > whole,
            "{name}: the crossfading box draws through the authored crossfade variant"
        );
    }
}
