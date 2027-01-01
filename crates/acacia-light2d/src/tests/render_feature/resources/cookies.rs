use super::*;
use crate::cookies::prepare_light_cookies_2d;
use crate::{PointLight2D, SpotLight2D};
use acacia_core::TextureRef;
use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
use acacia_ecs::World;
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_gpu::{RuntimeTextureEntry, RuntimeTextureRegistry, TextureFormat};
use acacia_render::{CookieAtlas, CookieAtlasError};
use acacia_rhi::{GraphicsLimits, Handle};
use glam::Vec2;

const WHITE: [u8; 4] = [255, 255, 255, 255];
const BLACK: [u8; 4] = [0, 0, 0, 255];
const UNLIT: [u8; 4] = [0, 0, 0, 255];

/// A world that resolves cookies but draws nothing.
fn cookie_world(gpu: &acacia_gpu::GpuDevice, cookies: LightCookies2D) -> World {
    let mut world = World::new();
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<PointLight2D>("PointLight2D");
    world.register_component::<SpotLight2D>("SpotLight2D");
    world.insert_resource(gpu.clone());
    world.insert_resource(RuntimeTextureRegistry::new());
    world.insert_resource(cookies);
    world
}

/// A square sRGB runtime texture of `size` texels whose texel at `(x, y)`,
/// `y` down from the top row, is `texel(x, y)`.
fn runtime_cookie(
    world: &mut World,
    size: u32,
    texel: impl Fn(u32, u32) -> [u8; 4],
) -> (Handle<RuntimeTextureEntry>, TextureRef) {
    let mut registry = world.resource_mut::<RuntimeTextureRegistry>();
    let handle = registry
        .create(size, size, TextureFormat::Rgba8UnormSrgb, &GraphicsLimits::default())
        .expect("create the cookie texture");
    let mut pixels = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            pixels.extend_from_slice(&texel(x, y));
        }
    }
    registry.set_pixels(handle, &pixels).unwrap();
    (
        handle,
        texture_ref_from_parts(TextureRefParts::RuntimeTexture(handle.value())),
    )
}

/// White in the top-right quadrant of an 8-texel cookie, black elsewhere.
fn top_right_quadrant(x: u32, y: u32) -> [u8; 4] {
    if x >= 4 && y < 4 { WHITE } else { BLACK }
}

fn point_light(intensity: f32, radius: f32) -> PointLight2D {
    PointLight2D::default()
        .with_intensity(intensity)
        .and_then(|light| light.with_radius(radius))
        .and_then(|light| light.with_falloff(1.0))
        .unwrap()
}

fn set_cookie(world: &mut World, entity: acacia_core::Entity, cookie: TextureRef) {
    world
        .get_component_mut::<PointLight2D>(entity)
        .expect("the light")
        .set_cookie(cookie);
}

#[test]
fn ready_cookies_take_one_atlas_slot_per_texture_and_copy_again_only_when_changed() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut world = cookie_world(&gpu, LightCookies2D::new());
    let (shared_handle, shared) = runtime_cookie(&mut world, 8, |_, _| WHITE);
    let (_, own) = runtime_cookie(&mut world, 4, |_, _| WHITE);
    spawn_light(&mut world, Vec2::ZERO, 0.0, PointLight2D::default().with_cookie(shared));
    spawn_light(&mut world, Vec2::ZERO, 0.0, SpotLight2D::default().with_cookie(shared));
    spawn_light(&mut world, Vec2::ZERO, 0.0, SpotLight2D::default().with_cookie(own));
    spawn_light(&mut world, Vec2::ZERO, 0.0, PointLight2D::default());

    prepare_light_cookies_2d(&mut world);
    let shared_rect = {
        let cookies = world.resource::<LightCookies2D>();
        let (shared_rect, own_rect) = (cookies.uv_rect(shared), cookies.uv_rect(own));
        assert!(
            shared_rect.is_some_and(|rect| rect[2] > 0.0 && rect[3] > 0.0) && own_rect.is_some(),
            "both cookies are resident: {shared_rect:?} {own_rect:?}"
        );
        assert_ne!(shared_rect, own_rect, "each texture has a slot of its own");
        assert_eq!(cookies.resolved.len(), 2, "a light without a cookie resolves nothing");
        assert_eq!(cookies.atlas_stats().copy_count, 2, "one copy per cookie texture");
        assert!(cookies.warned.is_empty());
        shared_rect
    };

    prepare_light_cookies_2d(&mut world);
    assert_eq!(
        world.resource::<LightCookies2D>().atlas_stats().copy_count,
        2,
        "an unchanged cookie is not copied again"
    );

    world
        .resource_mut::<RuntimeTextureRegistry>()
        .set_pixel(shared_handle, 0, 0, acacia_core::Vector4::new(0.0, 0.0, 0.0, 1.0))
        .unwrap();
    prepare_light_cookies_2d(&mut world);
    let cookies = world.resource::<LightCookies2D>();
    assert_eq!(
        cookies.atlas_stats().copy_count,
        3,
        "a changed cookie is copied in the frame it changed"
    );
    assert_eq!(cookies.uv_rect(shared), shared_rect, "and keeps its slot");
}

#[test]
fn a_cookie_whose_texture_is_not_ready_resolves_once_it_is() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut world = cookie_world(&gpu, LightCookies2D::new());
    let (_, cookie) = runtime_cookie(&mut world, 8, |_, _| WHITE);
    spawn_light(&mut world, Vec2::ZERO, 0.0, PointLight2D::default().with_cookie(cookie));
    let registry = world
        .remove_resource::<RuntimeTextureRegistry>()
        .expect("the texture registry");

    prepare_light_cookies_2d(&mut world);
    {
        let cookies = world.resource::<LightCookies2D>();
        assert_eq!(cookies.resolved.get(&cookie), Some(&Err(CookieAtlasError::NotReady)));
        assert_eq!(cookies.uv_rect(cookie), None);
        assert!(
            cookies.warned.is_empty(),
            "a cookie that is not ready draws without a warning"
        );
        assert_eq!(cookies.atlas_stats().resident_count, 0);
    }

    world.insert_resource(registry);
    prepare_light_cookies_2d(&mut world);
    assert!(world.resource::<LightCookies2D>().uv_rect(cookie).is_some());
}

#[test]
fn a_cookie_the_full_atlas_refuses_draws_without_it_until_it_fits() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    // Four 31-texel cookies fill a 64-texel atlas with its 1-texel padding.
    let mut world = cookie_world(&gpu, LightCookies2D::with_atlas(CookieAtlas::with_limits(64, 64)));
    let mut lights = Vec::new();
    for _ in 0..5 {
        let (_, cookie) = runtime_cookie(&mut world, 31, |_, _| WHITE);
        let entity = spawn_light(&mut world, Vec2::ZERO, 0.0, PointLight2D::default().with_cookie(cookie));
        lights.push((entity, cookie));
    }
    let (refused, refused_cookie) = lights[4];

    for frame in 0..2 {
        prepare_light_cookies_2d(&mut world);
        let cookies = world.resource::<LightCookies2D>();
        for &(_, cookie) in &lights[..4] {
            assert!(cookies.uv_rect(cookie).is_some(), "frame {frame}: the first four fit");
        }
        assert_eq!(
            cookies.resolved.get(&refused_cookie),
            Some(&Err(CookieAtlasError::AtlasFull)),
            "frame {frame}: the last light in entity order is refused"
        );
        assert_eq!(
            cookies.warned,
            std::collections::HashMap::from([(refused, CookieAtlasError::AtlasFull)]),
            "frame {frame}: the refused light stays warned, so it warns once"
        );
    }

    set_cookie(&mut world, lights[0].0, TextureRef::nil());
    prepare_light_cookies_2d(&mut world);
    let cookies = world.resource::<LightCookies2D>();
    assert!(
        cookies.uv_rect(refused_cookie).is_some(),
        "the refused cookie takes the slot no light uses any more"
    );
    assert!(
        cookies.warned.is_empty(),
        "a light that draws its cookie is no longer warned"
    );
}

#[test]
fn the_atlas_is_released_once_no_light_has_a_cookie() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut world = cookie_world(&gpu, LightCookies2D::new());
    let (_, cookie) = runtime_cookie(&mut world, 8, |_, _| WHITE);
    let light = spawn_light(&mut world, Vec2::ZERO, 0.0, PointLight2D::default().with_cookie(cookie));
    prepare_light_cookies_2d(&mut world);
    assert_eq!(world.resource::<LightCookies2D>().atlas_stats().resident_count, 1);

    set_cookie(&mut world, light, TextureRef::nil());
    prepare_light_cookies_2d(&mut world);
    let cookies = world.resource::<LightCookies2D>();
    assert_eq!(cookies.atlas_stats().resident_count, 0);
    assert!(cookies.resolved.is_empty());
}

const SIZE: u32 = 16;

/// A 16-unit square view drawn one pixel per unit, without a pixel grid.
fn square_view() -> LightViewport2D {
    LightViewport2D {
        world_rect: [-8.0, -8.0, 8.0, 8.0],
        cam_uniform: [0.0, 0.0, 8.0, 8.0],
        pixel_grid: [0.0; 4],
        ..Default::default()
    }
}

/// The pixels at world `(±3.5, ±3.5)` of [`square_view`]: top left, top
/// right, bottom left and bottom right.
const QUADRANTS: [(u32, u32); 4] = [(4, 4), (11, 4), (4, 11), (11, 11)];

fn quadrant_pixels(pixels: &[u8]) -> [[u8; 4]; 4] {
    QUADRANTS.map(|(x, y)| rgba_at(pixels, SIZE, x, y))
}

#[test]
fn a_cookie_shapes_a_point_light_by_quadrant_and_turns_with_the_node() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut world = light_world(&gpu, square_view());
    let (_, cookie) = runtime_cookie(&mut world, 8, top_right_quadrant);
    let light = spawn_light(&mut world, Vec2::ZERO, 0.0, point_light(4.0, 8.0));

    let plain = quadrant_pixels(&draw_light_world(&gpu, &mut world, SIZE, SIZE, FLAT_NORMAL_F16));
    assert!(
        plain.iter().all(|pixel| pixel[0] > 60),
        "every quadrant is lit: {plain:?}"
    );

    set_cookie(&mut world, light, cookie);
    let shaped = quadrant_pixels(&draw_light_world(&gpu, &mut world, SIZE, SIZE, FLAT_NORMAL_F16));
    assert!(shaped[1][0] > 60, "the white quadrant lights: {shaped:?}");
    assert_eq!(
        [shaped[0], shaped[2], shaped[3]],
        [UNLIT; 3],
        "the black quadrants do not: {shaped:?}"
    );

    *world
        .get_component_mut::<WorldTransform2D>(light)
        .expect("the light's transform") =
        acacia_ecs::engine::world_transform_2d(Vec2::ZERO, std::f32::consts::FRAC_PI_2, Vec2::ONE);
    let turned = quadrant_pixels(&draw_light_world(&gpu, &mut world, SIZE, SIZE, FLAT_NORMAL_F16));
    assert!(
        turned[0][0] > 60,
        "a quarter turn moves the white quadrant to the top left: {turned:?}"
    );
    assert_eq!(
        [turned[1], turned[2], turned[3]],
        [UNLIT; 3],
        "and leaves the rest dark: {turned:?}"
    );
}

#[test]
fn a_spot_cookie_scales_the_light_inside_its_cone() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut world = light_world(&gpu, square_view());
    let (_, red) = runtime_cookie(&mut world, 4, |_, _| [255, 0, 0, 255]);
    let spot = SpotLight2D::default()
        .with_intensity(4.0)
        .and_then(|light| light.with_radius(8.0))
        .and_then(|light| light.with_outer_angle(0.5))
        .and_then(|light| light.with_inner_angle(0.25))
        .unwrap();
    let light = spawn_light(&mut world, Vec2::ZERO, 0.0, spot);
    // World (4.5, 0.5) ahead of the light and (-4.5, -0.5) behind it.
    let (ahead, behind) = ((12, 7), (3, 8));

    let plain = draw_light_world(&gpu, &mut world, SIZE, SIZE, FLAT_NORMAL_F16);
    world
        .get_component_mut::<SpotLight2D>(light)
        .expect("the light")
        .set_cookie(red);
    let shaped = draw_light_world(&gpu, &mut world, SIZE, SIZE, FLAT_NORMAL_F16);

    let [r, g, b, _] = rgba_at(&plain, SIZE, ahead.0, ahead.1);
    assert!(
        r > 60 && r == g && g == b,
        "the plain spot is white ahead: {:?}",
        [r, g, b]
    );
    let tinted = rgba_at(&shaped, SIZE, ahead.0, ahead.1);
    assert!(
        tinted[0].abs_diff(r) <= 1 && tinted[1] == 0 && tinted[2] == 0,
        "the red cookie keeps only the red of the cone: {tinted:?} from {r}"
    );
    for pixels in [&plain, &shaped] {
        assert_eq!(
            rgba_at(pixels, SIZE, behind.0, behind.1),
            UNLIT,
            "nothing lights outside the cone"
        );
    }
}

#[test]
fn a_light_draws_as_without_a_cookie_until_its_cookie_is_ready() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut world = light_world(&gpu, square_view());
    let (_, cookie) = runtime_cookie(&mut world, 8, top_right_quadrant);
    let light = spawn_light(&mut world, Vec2::ZERO, 0.0, point_light(4.0, 8.0));
    let plain = draw_light_world(&gpu, &mut world, SIZE, SIZE, FLAT_NORMAL_F16);

    set_cookie(&mut world, light, cookie);
    let registry = world
        .remove_resource::<RuntimeTextureRegistry>()
        .expect("the texture registry");
    let loading = draw_light_world(&gpu, &mut world, SIZE, SIZE, FLAT_NORMAL_F16);
    assert!(
        loading == plain,
        "a cookie that is not ready draws the light as without one"
    );

    world.insert_resource(registry);
    let ready = quadrant_pixels(&draw_light_world(&gpu, &mut world, SIZE, SIZE, FLAT_NORMAL_F16));
    assert_eq!(
        ready[0], UNLIT,
        "the cookie shapes the light once it is ready: {ready:?}"
    );
}

#[test]
fn a_light_without_a_cookie_draws_the_same_while_the_atlas_holds_another() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let mut world = light_world(&gpu, square_view());
    spawn_light(&mut world, Vec2::new(1.0, -2.0), 0.0, point_light(4.0, 8.0));
    let alone = draw_light_world(&gpu, &mut world, SIZE, SIZE, FLAT_NORMAL_F16);

    // A cookie light far outside the view fills the atlas but uploads nothing.
    let (_, cookie) = runtime_cookie(&mut world, 8, top_right_quadrant);
    spawn_light(
        &mut world,
        Vec2::new(1000.0, 0.0),
        0.0,
        point_light(4.0, 8.0).with_cookie(cookie),
    );
    let beside = draw_light_world(&gpu, &mut world, SIZE, SIZE, FLAT_NORMAL_F16);
    assert_eq!(world.resource::<LightCookies2D>().atlas_stats().resident_count, 1);
    assert!(beside == alone, "a light without a cookie draws bit for bit as before");
}

#[test]
fn a_cookie_scales_a_banded_light_without_moving_its_band_edge() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let viewport = LightViewport2D {
        world_rect: [-8.0, -4.0, 8.0, 4.0],
        cam_uniform: [0.0, 0.0, 8.0, 4.0],
        pixel_grid: [-8.0, -4.0, 1.0, 1.0],
        ..Default::default()
    };
    let mut world = light_world(&gpu, viewport);
    // About three quarters of the light, the same over the whole view.
    let (_, grey) = runtime_cookie(&mut world, 4, |_, _| [225, 225, 225, 255]);
    let banded = PointLight2D::default()
        .with_intensity(50.0)
        .and_then(|light| light.with_radius(100.0))
        .and_then(|light| light.with_falloff(1.0))
        .unwrap()
        .with_falloff_bands(4);
    let light = spawn_light(&mut world, Vec2::new(-62.5, 0.0), 0.0, banded);
    let plain = draw_light_world(&gpu, &mut world, 64, 32, FLAT_NORMAL_F16);
    set_cookie(&mut world, light, grey);
    let shaped = draw_light_world(&gpu, &mut world, 64, 32, FLAT_NORMAL_F16);

    // The largest drop in red from one pixel to the next along a row, and
    // the column it leaves.
    let largest_drop = |pixels: &[u8], y: u32| {
        (0..63)
            .map(|x| {
                (
                    x,
                    rgba_at(pixels, 64, x, y)[0].saturating_sub(rgba_at(pixels, 64, x + 1, y)[0]),
                )
            })
            .max_by_key(|&(_, drop)| drop)
            .expect("a row has pixels")
    };
    for y in (0..32).step_by(4) {
        let (plain_edge, plain_drop) = largest_drop(&plain, y);
        let (shaped_edge, shaped_drop) = largest_drop(&shaped, y);
        assert!(
            plain_drop >= 20 && shaped_drop >= 20,
            "row {y} has a band edge: {plain_drop} {shaped_drop}"
        );
        assert_eq!(
            (plain_edge, shaped_edge),
            (31, 31),
            "row {y}: the band edge stays between art pixels 7 and 8"
        );
        let (dimmed, full) = (rgba_at(&shaped, 64, 0, y)[0], rgba_at(&plain, 64, 0, y)[0]);
        assert!(dimmed < full, "row {y}: the cookie dims the light: {dimmed} of {full}");
    }
}
