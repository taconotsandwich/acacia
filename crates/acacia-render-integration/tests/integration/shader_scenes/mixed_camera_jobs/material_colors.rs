//! One color, saved in a material and set by a C# script, a Rust script and a
//! tween. Each of them stores the sRGB color, which becomes linear light once
//! on its way to the shader, so all draw what a sprite of that color draws.

use std::sync::Arc;

use acacia_app::App;
use acacia_core::{AssetId, Color};
use acacia_ecs::{Entity, IncludeInactive, WorldAccess};
use acacia_gpu::GpuDevice;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_material::{MaterialLoader, UnlitMaterial};
use acacia_render::material::MaterialPropertyKind;
use acacia_render2d::SpriteRenderer;
use acacia_render3d::engine::{MaterialBindingLayouts, material_property_key_bits};
use acacia_render3d::{MaterialOverrides, MaterialPropertyKey, MeshRenderer, unlit_material_keys};
use acacia_rendering3d_ffi::material_overrides::acacia_material_overrides_set_uniform;
use acacia_script_host::access::{EventAccessRegistry, ResourceAccessRegistry};
use acacia_script_host::ctx::ScriptSeams;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiEntity, StatusCode};
use acacia_tween::{TweenClip, TweenClock, TweenPlugin, TweenSettings, TweenTarget};

use super::target_settings::project_box;
use super::{NO_EXTRA, pixel, render, world_space_app};

const TINT: Color = Color::new(230.0 / 255.0, 120.0 / 255.0, 60.0 / 255.0, 1.0);

/// Who sets the color of a box.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Writer {
    SavedMaterial,
    CSharp,
    Rust,
    Tween,
}

/// An Unlit material as a project holds it: the text the Inspector saves,
/// baked and loaded.
fn saved_unlit(color: Color) -> UnlitMaterial {
    let [r, g, b, a] = [color.r(), color.g(), color.b(), color.a()];
    let value: acacia_binary::Value = toml::from_str(&format!("base_color = [{r:?}, {g:?}, {b:?}, {a:?}]")).unwrap();
    let bytes = acacia_binary::binary_value::encode(&value).unwrap();
    MaterialLoader
        .load(&bytes, &mut LoadContext::new(AssetId::new()))
        .unwrap()
}

/// Pass the words the C# `MaterialOverrides.SetColor` passes.
fn set_from_csharp(app: &mut App, renderer: Entity, key: MaterialPropertyKey) {
    let words = [TINT.r(), TINT.g(), TINT.b(), TINT.a()].map(f32::to_bits);
    let status = enter_world(&mut app.world, |_| {
        // SAFETY: `words` is a live array of `words.len()` values.
        unsafe {
            acacia_material_overrides_set_uniform(
                FfiEntity::from(renderer),
                material_property_key_bits(key),
                MaterialPropertyKind::Color as u8,
                words.as_ptr(),
                words.len(),
            )
        }
    });
    assert_eq!(status, Some(StatusCode::Ok));
}

fn set_from_rust(app: &mut App, renderer: Entity, key: MaterialPropertyKey) {
    let mut resources = ResourceAccessRegistry::new();
    resources.register::<MaterialBindingLayouts>();
    let seams = ScriptSeams::new(Arc::new(resources), Arc::new(EventAccessRegistry::new()));
    let world = WorldAccess::from_shared(&app.world);
    let mut ctx = acacia_script_host::engine::new_script_ctx(renderer, 0.0, 0.0, 0.0, world, &seams);
    MaterialOverrides::set_color(&mut ctx, renderer, key, TINT).unwrap();
}

fn set_by_tween(app: &mut App, renderer: Entity, key: MaterialPropertyKey) {
    let settings = TweenSettings {
        clock: TweenClock::Manual,
        ..Default::default()
    };
    let target = TweenTarget::material_color(renderer, key).unwrap();
    let clip = TweenClip::to(target, TINT, 1.0, settings).unwrap();
    acacia_tween::engine::clip_play(&clip, &mut app.world).unwrap();
    TweenPlugin::advance_manual(&mut app.world, 1.0).unwrap();
}

/// What a box in an Unlit material and one in a project material draw when
/// `writer` sets their color.
fn boxes(gpu: &GpuDevice, writer: Writer) -> [[u8; 4]; 2] {
    let own = if writer == Writer::SavedMaterial {
        TINT
    } else {
        Color::WHITE
    };
    let (mut app, target, _, _) = world_space_app(gpu, 1, saved_unlit(own), NO_EXTRA);
    let mut unlit = None;
    app.world
        .for_each_component::<MeshRenderer>(IncludeInactive, |entity, _| unlit = Some(entity));
    let unlit = unlit.expect("the scene has a box");
    let project = project_box(&mut app, own);
    // A frame loads the materials, and with them what a script can set.
    render(&mut app, &target, gpu);
    for (renderer, key) in [
        (unlit, unlit_material_keys::BASE_COLOR),
        (project, MaterialPropertyKey::new("tint")),
    ] {
        match writer {
            Writer::SavedMaterial => {}
            Writer::CSharp => set_from_csharp(&mut app, renderer, key),
            Writer::Rust => set_from_rust(&mut app, renderer, key),
            Writer::Tween => set_by_tween(&mut app, renderer, key),
        }
    }
    let pixels = render(&mut app, &target, gpu);
    [24, 40].map(|x| pixel(&pixels, x))
}

/// What a sprite in the same color draws in the same scene.
fn sprite(gpu: &GpuDevice) -> [u8; 4] {
    let (mut app, target, _, sprite) = world_space_app(gpu, 1, UnlitMaterial::default(), NO_EXTRA);
    app.world
        .get_component_mut::<SpriteRenderer>(sprite)
        .unwrap()
        .set_color(TINT);
    pixel(&render(&mut app, &target, gpu), 40)
}

#[test]
fn a_color_draws_the_same_pixel_whoever_sets_it() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let sprite = sprite(&gpu);
    for writer in [Writer::SavedMaterial, Writer::CSharp, Writer::Rust, Writer::Tween] {
        let [unlit, project] = boxes(&gpu, writer);
        assert_eq!(unlit, sprite, "{writer:?}, an engine material");
        assert_eq!(project, sprite, "{writer:?}, a project material");
    }
}
