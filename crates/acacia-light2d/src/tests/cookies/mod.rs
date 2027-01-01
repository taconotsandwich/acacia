use super::*;
use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
use glam::Vec2;

fn light_world() -> World {
    let mut world = World::new();
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<PointLight2D>("PointLight2D");
    world.register_component::<SpotLight2D>("SpotLight2D");
    world
}

fn texture(bits: u64) -> TextureRef {
    texture_ref_from_parts(TextureRefParts::RuntimeTexture(bits))
}

fn placed() -> WorldTransform2D {
    acacia_ecs::engine::world_transform_2d(Vec2::new(1.0, 2.0), 0.0, Vec2::ONE)
}

#[test]
fn only_placed_point_and_spot_lights_with_a_cookie_request_one_in_entity_order() {
    let mut world = light_world();
    let (a, b) = (texture(1), texture(2));
    let spot = world.spawn();
    world.add_component(spot, placed());
    world.add_component(spot, SpotLight2D::default().with_cookie(a));
    let plain = world.spawn();
    world.add_component(plain, placed());
    world.add_component(plain, PointLight2D::default());
    let unplaced = world.spawn();
    world.add_component(unplaced, PointLight2D::default().with_cookie(b));
    let point = world.spawn();
    world.add_component(point, placed());
    world.add_component(point, PointLight2D::default().with_cookie(a));
    let both = world.spawn();
    world.add_component(both, placed());
    world.add_component(both, SpotLight2D::default().with_cookie(a));
    world.add_component(both, PointLight2D::default().with_cookie(b));

    let mut requests = Vec::new();
    collect_requests(&world, &mut requests);
    let requested: Vec<_> = requests
        .iter()
        .map(|request| (request.entity, request.texture))
        .collect();
    assert_eq!(requested, [(spot, a), (point, a), (both, b), (both, a)]);
    assert!(has_cookie_light(&world));
}

#[test]
fn without_a_gpu_no_cookie_resolves() {
    let mut world = light_world();
    world.insert_resource(LightCookies2D::new());
    let light = world.spawn();
    world.add_component(light, placed());
    world.add_component(light, PointLight2D::default().with_cookie(texture(1)));

    prepare_light_cookies_2d(&mut world);
    let cookies = world.resource::<LightCookies2D>();
    assert!(cookies.resolved.is_empty());
    assert!(cookies.warned.is_empty());
    assert_eq!(cookies.atlas_stats().resident_count, 0);
}

#[test]
fn cookie_state_clears_once_no_light_has_a_cookie() {
    let mut world = light_world();
    let light = world.spawn();
    world.add_component(light, placed());
    world.add_component(light, PointLight2D::default());
    assert!(!has_cookie_light(&world));
    let mut cookies = LightCookies2D::new();
    cookies.resolved.insert(texture(1), Ok([0.0, 0.0, 0.5, 0.5]));
    cookies.warned.insert(light, CookieAtlasError::AtlasFull);
    world.insert_resource(cookies);

    prepare_light_cookies_2d(&mut world);
    let cookies = world.resource::<LightCookies2D>();
    assert!(cookies.resolved.is_empty());
    assert!(cookies.warned.is_empty());
    assert_eq!(cookies.uv_rect(texture(1)), None);
}

#[test]
fn layout_entries_declare_a_filterable_atlas_and_its_filtering_sampler() {
    let [texture, sampler] = LightCookies2D::layout_entries(4, 5);
    assert_eq!(texture.binding, 4);
    assert_eq!(
        texture.ty,
        BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable: true },
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        }
    );
    assert_eq!(sampler.binding, 5);
    assert_eq!(sampler.ty, BindingType::Sampler(SamplerBindingType::Filtering));
    for entry in [texture, sampler] {
        assert_eq!(entry.visibility, ShaderStages::FRAGMENT);
        assert_eq!(entry.count, None);
    }
}
