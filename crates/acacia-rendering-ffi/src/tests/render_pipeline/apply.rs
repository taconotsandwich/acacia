use std::sync::atomic::{AtomicUsize, Ordering};

use acacia_ecs::World;
use acacia_render::CameraRenderers;
use acacia_scripting_core::ffi::world_ptr::enter_world;

use super::*;

static APPLIED_3D: AtomicUsize = AtomicUsize::new(0);
static APPLIED_2D: AtomicUsize = AtomicUsize::new(0);

fn record_3d(_world: &mut World, _config: &AcaciaRendererConfig) {
    APPLIED_3D.fetch_add(1, Ordering::SeqCst);
}

fn record_2d(world: &mut World, config: &AcaciaRendererConfig) {
    APPLIED_2D.fetch_add(1, Ordering::SeqCst);
    assert!(
        world.get_resource::<AcaciaRenderer>().is_some(),
        "the settings apply once the renderer is in place"
    );
    assert_eq!(
        config.settings.get("isometric_angle"),
        Some(&acacia_binary::Value::Float(30.0))
    );
}

fn apply(source: &str) -> StatusCode {
    let value: acacia_binary::Value = toml::from_str(source).expect("test config must parse");
    let payload = acacia_binary::binary_value::encode(&value).unwrap();
    // SAFETY: `payload` is `payload.len()` readable bytes.
    unsafe { acacia_render_pipeline_apply_config(payload.as_ptr(), payload.len() as i32) }
}

#[test]
fn applying_a_renderer_applies_the_settings_of_its_camera_kind_only() {
    let mut world = World::new();
    world.insert_resource(AcaciaRenderer::new());
    world.insert_resource(RenderFeatureConstructorRegistry::new());
    let mut renderers = CameraRenderers::default();
    renderers.register_kind_settings(CameraSourceKind::Camera3D, record_3d);
    renderers.register_kind_settings(CameraSourceKind::Camera2D, record_2d);
    world.insert_resource(renderers);

    enter_world(&mut world, |_| {
        let status = apply("type = \"AcaciaRenderer2DAsset\"\nsettings = { isometric_angle = 30.0 }\n");
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(
            (APPLIED_3D.load(Ordering::SeqCst), APPLIED_2D.load(Ordering::SeqCst)),
            (0, 1)
        );

        let refused = apply("type = \"AcaciaRenderer3DAsset\"\n[[features]]\nid = \"acacia::unknown\"\n");
        assert_eq!(refused, StatusCode::InvalidArgument);
        assert_eq!(
            APPLIED_3D.load(Ordering::SeqCst),
            0,
            "a refused renderer applies no settings"
        );

        assert_eq!(apply("type = \"AcaciaRenderer3DAsset\"\n"), StatusCode::Ok);
        assert_eq!(
            (APPLIED_3D.load(Ordering::SeqCst), APPLIED_2D.load(Ordering::SeqCst)),
            (1, 1)
        );
    })
    .expect("no world is bound");
}
