//! What assembly logs of a registration made after it.

use tracing::Level;

use super::*;
use crate::test_logs::logged;

fn late(id: &str) -> String {
    RenderConfigError::RegisteredAfterAssembly { id: id.to_owned() }.to_string()
}

fn insert_late(_pipeline: &mut AcaciaRenderer) {}

fn apply_late(_world: &mut World, _config: &AcaciaRendererConfig) {}

#[test]
fn a_registration_after_assembly_is_logged_with_its_id() {
    let mut world = World::new();
    world.insert_resource(AcaciaRenderer::new());
    let before = logged(Level::ERROR, || {
        RenderFeatureConstructorRegistry::ensure_in(&mut world).register(
            RenderFeatureDescriptor::new("acacia::early", "EarlyFeatureAsset"),
            |_| Ok(presence("early")),
        );
    });
    assert!(
        before.is_empty(),
        "a registration before assembly is expected, got {before:?}"
    );

    let errors = logged(Level::ERROR, || {
        assemble_renderers(&mut world, &RendererManifest::default()).unwrap();
        RenderFeatureConstructorRegistry::ensure_in(&mut world)
            .register(RenderFeatureDescriptor::new("acacia::late", "LateFeatureAsset"), |_| {
                Ok(presence("late"))
            });
        let mut renderers = world.resource_mut::<CameraRenderers>();
        renderers.register_kind_initializer(CameraSourceKind::Camera3D, insert_late);
        renderers.insert_kind(CameraSourceKind::Camera2D, AcaciaRenderer::new());
        renderers.register_kind_settings(CameraSourceKind::Camera2D, apply_late);
        renderers.register_baseline_hook(insert_late);
    });

    assert_eq!(
        errors,
        [
            late("acacia::late"),
            late("Camera3D"),
            late("Camera2D"),
            late("Camera2D"),
            late("baseline_hook")
        ]
    );
}

#[test]
fn a_kind_inserted_after_assembly_is_composed_by_the_next_assembly() {
    let sprites = baked("sprites-2d", "acacia.render.renderer2d", &["acacia::sprites"]);
    let mut world = World::new();
    world.insert_resource(AcaciaRenderer::new());
    world.insert_resource(presence_registry(&["acacia::sprites"]));
    assemble_renderers(&mut world, &RendererManifest::default()).unwrap();
    let mut chain = AcaciaRenderer::new();
    chain.add_feature(presence("acacia::sprites"));
    logged(Level::ERROR, || {
        world
            .resource_mut::<CameraRenderers>()
            .insert_kind(CameraSourceKind::Camera2D, chain);
    });

    let manifest = manifest(&[&sprites], None, Some(&sprites));
    let first = assemble_renderers(&mut world, &manifest).unwrap();
    let second = assemble_renderers(&mut world, &manifest).unwrap();

    assert_eq!(first, second);
    let renderers = world.resource::<CameraRenderers>();
    assert_eq!(
        ids(renderers.kind_renderer(CameraSourceKind::Camera2D).unwrap()),
        [("acacia::sprites", true)]
    );
    assert!(world.resource::<AcaciaRenderer>().feature_info().is_empty());
}
