use acacia_core::engine::EntityBits;
use std::sync::{Arc, Mutex};

use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
use acacia_core::{AssetId, TextureRef};
use acacia_ecs::{Entity, World, WorldTransform3D};
use acacia_gpu::{RuntimeTextureRegistry, TextureFormat};
use acacia_light3d::engine::{IES_THETA_SAMPLES, IesSymmetry, IesTable, encode_ies_rgba8};
use acacia_light3d::{DirectionalLight3D, PointLight3D, RectLight, SpotLight3D};
use acacia_loader::AssetServer;
use acacia_rhi::GraphicsLimits;
use tracing_subscriber::layer::SubscriberExt;

use crate::light_buffer::LIGHT_PARAM_NONE;
use crate::light_cookies::{LightCookies3D, prepare_light_cookies};

#[derive(Clone, Default)]
struct LogSink(Arc<Mutex<Vec<String>>>);

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for LogSink {
    fn on_event(&self, event: &tracing::Event<'_>, _ctx: tracing_subscriber::layer::Context<'_, S>) {
        let mut message = String::new();
        struct Visitor<'a>(&'a mut String);
        impl tracing::field::Visit for Visitor<'_> {
            fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                if !self.0.is_empty() {
                    self.0.push(' ');
                }
                self.0.push_str(&format!("{}={value:?}", field.name()));
            }
        }
        event.record(&mut Visitor(&mut message));
        self.0.lock().unwrap().push(message);
    }
}

fn capture_logs(action: impl FnOnce()) -> Vec<String> {
    let sink = LogSink::default();
    let subscriber = tracing_subscriber::Registry::default().with(sink.clone());
    acacia_tracing_test_support::with_subscriber(subscriber, action);
    sink.0.lock().unwrap().clone()
}

fn test_world_with_limits(atlas_size: u32, max_slot_size: u32) -> Option<World> {
    let gpu = acacia_gpu_test_support::linked_gpu()?;
    let mut world = World::new();
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_component::<DirectionalLight3D>("DirectionalLight3D");
    world.register_component::<PointLight3D>("PointLight3D");
    world.register_component::<SpotLight3D>("SpotLight3D");
    world.register_component::<RectLight>("RectLight");
    world.insert_resource(gpu);
    world.insert_resource(RuntimeTextureRegistry::new());
    world.insert_resource(AssetServer::new());
    world.insert_resource(LightCookies3D::with_atlas_limits(atlas_size, max_slot_size));
    Some(world)
}

#[test]
fn full_atlas_skips_overflowing_light_and_warns_once_per_light() {
    let Some(mut world) = test_world_with_limits(64, 64) else {
        return;
    };

    // 4 cookies of 31x31 fill a 64x64 atlas (1px padding); the 5th overflows.
    let mut entities = Vec::new();
    for _ in 0..5 {
        let handle = world
            .resource_mut::<RuntimeTextureRegistry>()
            .create(31, 31, TextureFormat::Rgba8UnormSrgb, &GraphicsLimits::default())
            .unwrap();
        let entity = world.spawn();
        world.insert(
            entity,
            SpotLight3D::default().with_cookie(texture_ref_from_parts(TextureRefParts::RuntimeTexture(handle.value()))),
        );
        world.insert(entity, WorldTransform3D::identity());
        entities.push(entity);
    }

    let first_logs = capture_logs(|| {
        prepare_light_cookies(&mut world);
    });
    let full_warnings_first = first_logs
        .iter()
        .filter(|line| line.contains("light cookie atlas is full"))
        .count();
    assert_eq!(full_warnings_first, 1, "expected 1 warning, got {first_logs:?}");

    {
        let cookies = world.resource::<LightCookies3D>();
        let assigned = entities
            .iter()
            .filter(|&&e| cookies.cookie_slot(e) != LIGHT_PARAM_NONE)
            .count();
        assert_eq!(assigned, 4, "4 lights fit and 1 falls back without cookie");
    }

    // Second frame with the same full atlas must not warn again for that light.
    let second_logs = capture_logs(|| {
        prepare_light_cookies(&mut world);
    });
    let full_warnings_second = second_logs
        .iter()
        .filter(|line| line.contains("light cookie atlas is full"))
        .count();
    assert_eq!(
        full_warnings_second, 0,
        "full-atlas warning must fire once per light, got {second_logs:?}"
    );
}

#[test]
fn changing_runtime_cookie_copies_on_change_and_not_on_idle_frames() {
    let Some(mut world) = test_world_with_limits(256, 128) else {
        return;
    };
    let handle = world
        .resource_mut::<RuntimeTextureRegistry>()
        .create(8, 8, TextureFormat::Rgba8UnormSrgb, &GraphicsLimits::default())
        .unwrap();
    let entity = world.spawn();
    world.insert(
        entity,
        DirectionalLight3D::default()
            .with_cookie(texture_ref_from_parts(TextureRefParts::RuntimeTexture(handle.value()))),
    );
    world.insert(entity, WorldTransform3D::identity());

    prepare_light_cookies(&mut world);
    assert_eq!(world.resource::<LightCookies3D>().atlas_stats().copy_count, 1);
    assert_ne!(world.resource::<LightCookies3D>().cookie_slot(entity), LIGHT_PARAM_NONE);

    // Idle frame: zero additional copies.
    prepare_light_cookies(&mut world);
    assert_eq!(world.resource::<LightCookies3D>().atlas_stats().copy_count, 1);

    // Mutate pixel -> next frame copies again.
    world
        .resource_mut::<RuntimeTextureRegistry>()
        .set_pixel(handle, 1, 1, acacia_core::Vector4::new(1.0, 0.5, 0.25, 1.0))
        .unwrap();
    prepare_light_cookies(&mut world);
    assert_eq!(world.resource::<LightCookies3D>().atlas_stats().copy_count, 2);

    // Idle again -> stays at 2.
    prepare_light_cookies(&mut world);
    assert_eq!(world.resource::<LightCookies3D>().atlas_stats().copy_count, 2);
}

#[test]
fn loading_cookie_and_valid_ies_runtime_texture_behave_as_specified() {
    let Some(mut world) = test_world_with_limits(256, 128) else {
        return;
    };

    // Unloaded asset cookie draws without cookie (LIGHT_PARAM_NONE) and allocates nothing.
    let pending_id = AssetId::new();
    let pending_entity = world.spawn();
    world.insert(
        pending_entity,
        PointLight3D::default().with_cookie(texture_ref_from_parts(TextureRefParts::Texture(pending_id))),
    );
    world.insert(pending_entity, WorldTransform3D::identity());

    // Valid encoded IES table via runtime texture uploads via decode_ies_rgba8.
    let ies_table = IesTable {
        theta_samples: IES_THETA_SAMPLES,
        phi_samples: 1,
        theta_min_deg: 0.0,
        theta_max_deg: 90.0,
        phi_min_deg: 0.0,
        phi_max_deg: 0.0,
        symmetry: IesSymmetry::Axial,
        values: vec![0.75; IES_THETA_SAMPLES as usize],
    };
    let (w, h, rgba) = encode_ies_rgba8(&ies_table).unwrap();
    let ies_handle = world
        .resource_mut::<RuntimeTextureRegistry>()
        .create(w, h, TextureFormat::Rgba8Unorm, &GraphicsLimits::default())
        .unwrap();

    world
        .resource_mut::<RuntimeTextureRegistry>()
        .set_pixels(ies_handle, &rgba)
        .unwrap();
    let ies_entity = world.spawn();
    world.insert(
        ies_entity,
        PointLight3D::default().with_ies_profile(texture_ref_from_parts(TextureRefParts::RuntimeTexture(
            ies_handle.value(),
        ))),
    );
    world.insert(ies_entity, WorldTransform3D::identity());

    prepare_light_cookies(&mut world);
    let cookies = world.resource::<LightCookies3D>();
    assert_eq!(cookies.cookie_slot(pending_entity), LIGHT_PARAM_NONE);
    assert_ne!(cookies.ies_slot(ies_entity), LIGHT_PARAM_NONE);
    assert_eq!(cookies.atlas_stats().copy_count, 1);

    // Idle frame performs no re-upload for IES either.
    drop(cookies);
    prepare_light_cookies(&mut world);
    assert_eq!(world.resource::<LightCookies3D>().atlas_stats().copy_count, 1);
    assert_eq!(
        world.resource::<LightCookies3D>().cookie_slot(Entity::new(99999, 0)),
        LIGHT_PARAM_NONE
    );
    assert_eq!(
        world.resource::<LightCookies3D>().ies_slot(Entity::new(99999, 0)),
        LIGHT_PARAM_NONE
    );
    assert!(TextureRef::nil().is_nil());
}

#[test]
fn atlas_repack_recopies_earlier_active_lights_in_the_same_frame() {
    let Some(mut world) = test_world_with_limits(64, 64) else {
        return;
    };

    // Frame 1: 4 cookies of 31x31 fill the 64x64 atlas (4 copies).
    let mut entities = Vec::new();
    for _ in 0..4 {
        let handle = world
            .resource_mut::<RuntimeTextureRegistry>()
            .create(31, 31, TextureFormat::Rgba8UnormSrgb, &GraphicsLimits::default())
            .unwrap();
        let entity = world.spawn();
        world.insert(
            entity,
            SpotLight3D::default().with_cookie(texture_ref_from_parts(TextureRefParts::RuntimeTexture(handle.value()))),
        );
        world.insert(entity, WorldTransform3D::identity());
        entities.push(entity);
    }
    prepare_light_cookies(&mut world);
    assert_eq!(world.resource::<LightCookies3D>().atlas_stats().copy_count, 4);

    // Frame 2: despawn the first three lights (leaving the last surviving light
    // placed earlier in the pass) and add a new 5th cookie that triggers a
    // shelf repack mid-pass.
    for &stale in &entities[..3] {
        world.despawn(stale);
    }
    let survivor = entities[3];
    let newcomer_handle = world
        .resource_mut::<RuntimeTextureRegistry>()
        .create(31, 31, TextureFormat::Rgba8UnormSrgb, &GraphicsLimits::default())
        .unwrap();
    let newcomer = world.spawn();
    world.insert(
        newcomer,
        SpotLight3D::default().with_cookie(texture_ref_from_parts(TextureRefParts::RuntimeTexture(
            newcomer_handle.value(),
        ))),
    );
    world.insert(newcomer, WorldTransform3D::identity());

    prepare_light_cookies(&mut world);
    let stats = world.resource::<LightCookies3D>().atlas_stats();
    assert_eq!(stats.repack_count, 1);
    assert_eq!(
        stats.copy_count, 6,
        "repack must copy both the newcomer and the moved survivor in the same frame"
    );
    assert_ne!(
        world.resource::<LightCookies3D>().cookie_slot(survivor),
        LIGHT_PARAM_NONE
    );
    assert_ne!(
        world.resource::<LightCookies3D>().cookie_slot(newcomer),
        LIGHT_PARAM_NONE
    );

    // Frame 3 (idle): neither light re-copies.
    prepare_light_cookies(&mut world);
    assert_eq!(world.resource::<LightCookies3D>().atlas_stats().copy_count, 6);
}

#[test]
fn removing_last_cookie_light_releases_gpu_atlas_and_table_buffer() {
    let Some(mut world) = test_world_with_limits(128, 64) else {
        return;
    };
    let handle = world
        .resource_mut::<RuntimeTextureRegistry>()
        .create(8, 8, TextureFormat::Rgba8UnormSrgb, &GraphicsLimits::default())
        .unwrap();
    let entity = world.spawn();
    world.insert(
        entity,
        DirectionalLight3D::default()
            .with_cookie(texture_ref_from_parts(TextureRefParts::RuntimeTexture(handle.value()))),
    );
    world.insert(entity, WorldTransform3D::identity());

    prepare_light_cookies(&mut world);
    {
        let cookies = world.resource::<LightCookies3D>();
        assert!(cookies.is_active());
        assert!(cookies.atlas_view().is_some());
        assert!(cookies.table_buffer().is_some());
    }

    world.despawn(entity);
    prepare_light_cookies(&mut world);
    {
        let cookies = world.resource::<LightCookies3D>();
        assert!(!cookies.is_active());
        assert!(cookies.atlas_view().is_none());
        assert!(cookies.table_buffer().is_none());
        assert_eq!(cookies.atlas_stats().resident_count, 0);
    }
}

#[test]
fn unsupported_cookie_warns_once_and_never_allocates_slot() {
    let Some(mut world) = test_world_with_limits(128, 64) else {
        return;
    };
    let mut render_reg = acacia_gpu::RuntimeRenderTextureRegistry::new();
    let rt_handle = render_reg.create(8, 8, TextureFormat::Rgba8UnormSrgb).unwrap();
    world.insert_resource(render_reg);

    let entity = world.spawn();
    world.insert(
        entity,
        SpotLight3D::default().with_cookie(texture_ref_from_parts(TextureRefParts::RuntimeRenderTexture(
            rt_handle.value(),
        ))),
    );
    world.insert(entity, WorldTransform3D::identity());

    let first_logs = capture_logs(|| prepare_light_cookies(&mut world));
    assert_eq!(
        first_logs
            .iter()
            .filter(|line| line.contains("light cookie texture format or sample count is unsupported"))
            .count(),
        1,
        "expected 1 unsupported warning, got {first_logs:?}"
    );
    assert_eq!(world.resource::<LightCookies3D>().cookie_slot(entity), LIGHT_PARAM_NONE);
    assert_eq!(world.resource::<LightCookies3D>().atlas_stats().resident_count, 0);

    let second_logs = capture_logs(|| prepare_light_cookies(&mut world));
    assert_eq!(
        second_logs
            .iter()
            .filter(|line| line.contains("light cookie texture format or sample count is unsupported"))
            .count(),
        0,
        "unsupported cookie warning must fire once per light, got {second_logs:?}"
    );
    assert_eq!(world.resource::<LightCookies3D>().cookie_slot(entity), LIGHT_PARAM_NONE);
}
