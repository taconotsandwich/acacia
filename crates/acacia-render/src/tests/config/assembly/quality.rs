//! Assembly at a quality level: what a level changes, how one is picked,
//! and switching between them.

use acacia_loader::BakedQualityLevel;
use acacia_rhi::GraphicsFeatures;

use super::*;
use crate::settings::{AcaciaRenderPipelineAsset, AcaciaRenderQualityLevel};
use crate::{RenderTargetConfig, RenderTargetSettings};

const FEATURES: [&str; 3] = ["acacia::bloom", "acacia::tonemap", "acacia::ssr"];

/// A registry of [`presence`] features for [`FEATURES`] that counts what it
/// constructs, so a test can tell an assembly from none.
fn counting_registry() -> (RenderFeatureConstructorRegistry, Arc<AtomicUsize>) {
    let constructed = Arc::new(AtomicUsize::new(0));
    let mut registry = RenderFeatureConstructorRegistry::new();
    for id in FEATURES {
        let constructed = Arc::clone(&constructed);
        registry.register(RenderFeatureDescriptor::new(id, "PresenceFeatureAsset"), move |_kind| {
            constructed.fetch_add(1, Ordering::Relaxed);
            Ok(presence(id))
        });
    }
    (registry, constructed)
}

fn world_with_live_renderer() -> World {
    let mut world = World::new();
    world.insert_resource(AcaciaRenderer::new());
    world.insert_resource(presence_registry(&FEATURES));
    world
}

/// Pipeline settings whose own render target draws at 4x MSAA, with `levels`.
fn pipeline_settings(levels: Vec<AcaciaRenderQualityLevel>) -> AcaciaRenderPipelineAsset {
    AcaciaRenderPipelineAsset {
        render_target: RenderTargetConfig {
            render_scale: Some(1.0),
            sample_count: Some(4),
            ..RenderTargetConfig::default()
        },
        quality_levels: levels,
        ..AcaciaRenderPipelineAsset::default()
    }
}

fn level(defaults: &[&BakedRenderer], substitutions: &[(&BakedRenderer, &BakedRenderer)]) -> BakedQualityLevel {
    BakedQualityLevel {
        defaults: defaults.iter().map(|renderer| renderer.id).collect(),
        substitutions: substitutions
            .iter()
            .map(|(renderer, substitute)| (renderer.id, substitute.id))
            .collect(),
    }
}

fn default_3d(world: &World) -> AssetReferenceResolution {
    world
        .resource::<CameraRenderers>()
        .resolve(None, Some(CameraSourceKind::Camera3D))
}

#[test]
fn a_project_without_levels_assembles_as_before_and_keeps_its_render_target() {
    let main = baked("main-3d", "acacia.render.renderer3d", &["acacia::bloom"]);
    let other = baked("other-3d", "acacia.render.renderer3d", &["acacia::tonemap"]);
    let manifest = manifest(&[&main, &other], Some(&main), None);
    let target = RenderTargetSettings {
        sample_count: 2,
        ..RenderTargetSettings::default()
    };
    let assembled = |settings: Option<AcaciaRenderPipelineAsset>| {
        let mut world = world_with_live_renderer();
        world.insert_resource(target);
        if let Some(settings) = settings {
            world.insert_resource(settings);
        }
        let diagnostics = assemble_on(&mut world, &manifest, Some(&capabilities())).unwrap();
        let renderers = world.resource::<CameraRenderers>();
        let composed = ids(renderers.renderer(other.id).unwrap());
        let level = renderers.assembled_quality_level();
        drop(renderers);
        (
            diagnostics,
            ids(&world.resource::<AcaciaRenderer>()),
            composed,
            level,
            *world.resource::<RenderTargetSettings>(),
        )
    };

    let without_settings = assembled(None);
    let with_settings = assembled(Some(pipeline_settings(Vec::new())));

    assert_eq!(with_settings, without_settings);
    assert_eq!(with_settings.1, [("acacia::bloom", true)]);
    assert_eq!(with_settings.3, None);
    assert_eq!(with_settings.4, target, "no level leaves the render target as it was");
}

#[test]
fn a_level_replaces_only_the_defaults_and_render_target_values_it_sets() {
    let high = baked("high-3d", "acacia.render.renderer3d", &["acacia::bloom"]);
    let low = baked("low-3d", "acacia.render.renderer3d", &["acacia::tonemap"]);
    let sprites = baked("sprites-2d", "acacia.render.renderer2d", &["acacia::ssr"]);
    let mut world = world_with_live_renderer();
    // The built-in 2D renderer hosts the 2D default through its sprites,
    // the feature that serves Camera2D alone.
    world.insert_resource(presence_registry(&[
        FEATURES[0],
        FEATURES[1],
        FEATURES[2],
        "acacia::sprites",
    ]));
    let mut renderers = CameraRenderers::default();
    let mut builtin_2d = AcaciaRenderer::new();
    builtin_2d.add_feature(presence("acacia::sprites"));
    renderers.insert_kind(CameraSourceKind::Camera2D, builtin_2d);
    world.insert_resource(renderers);
    world.insert_resource(pipeline_settings(vec![
        AcaciaRenderQualityLevel::new().with_sample_count(1),
    ]));
    let manifest = RendererManifest {
        quality_levels: vec![level(&[&low], &[])],
        ..manifest(&[&high, &low, &sprites], Some(&high), Some(&sprites))
    };

    assemble_renderers(&mut world, &manifest).unwrap();

    let renderers = world.resource::<CameraRenderers>();
    assert_eq!(renderers.assembled_quality_level(), Some(0));
    assert_eq!(
        renderers.resolve(None, Some(CameraSourceKind::Camera3D)),
        AssetReferenceResolution::ProjectDefault(low.id)
    );
    assert_eq!(
        renderers.resolve(None, Some(CameraSourceKind::Camera2D)),
        AssetReferenceResolution::ProjectDefault(sprites.id),
        "a level that names no 2D default keeps the project's"
    );
    assert!(
        renderers.renderer(high.id).unwrap().has_feature("acacia::bloom"),
        "the project's default draws for the cameras that name it"
    );
    assert!(
        renderers
            .kind_renderer(CameraSourceKind::Camera2D)
            .unwrap()
            .has_feature("acacia::ssr")
    );
    drop(renderers);
    assert_eq!(ids(&world.resource::<AcaciaRenderer>()), [("acacia::tonemap", true)]);
    let target = *world.resource::<RenderTargetSettings>();
    assert_eq!(target.sample_count, 1);
    assert_eq!(target.render_scale, 1.0);
}

#[test]
fn automatic_selection_takes_the_last_level_the_device_meets_else_the_settings_own() {
    let base = baked("base-3d", "acacia.render.renderer3d", &[]);
    let levels = [
        baked("any-device-3d", "acacia.render.renderer3d", &[]),
        baked("cube-arrays-3d", "acacia.render.renderer3d", &[]),
        baked("multiview-3d", "acacia.render.renderer3d", &[]),
    ];
    let manifest = RendererManifest {
        quality_levels: levels.iter().map(|renderer| level(&[renderer], &[])).collect(),
        ..manifest(&[&base, &levels[0], &levels[1], &levels[2]], Some(&base), None)
    };
    let settings = pipeline_settings(vec![
        AcaciaRenderQualityLevel::new(),
        AcaciaRenderQualityLevel::new().with_minimum_features(GraphicsFeatures::CUBE_ARRAY_TEXTURES),
        AcaciaRenderQualityLevel::new()
            .with_minimum_features(GraphicsFeatures::CUBE_ARRAY_TEXTURES | GraphicsFeatures::MULTIVIEW),
    ]);
    let selected = |settings: Option<&AcaciaRenderPipelineAsset>, features: Option<GraphicsFeatures>| {
        let mut world = world_with_live_renderer();
        if let Some(settings) = settings {
            world.insert_resource(settings.clone());
        }
        let device = features.map(|features| GraphicsCapabilities {
            features,
            ..capabilities()
        });
        assemble_on(&mut world, &manifest, device.as_ref()).unwrap();
        let level = world.resource::<CameraRenderers>().assembled_quality_level();
        (level, default_3d(&world))
    };
    let at = |level: usize| (Some(level), AssetReferenceResolution::ProjectDefault(levels[level].id));

    assert_eq!(selected(Some(&settings), Some(GraphicsFeatures::empty())), at(0));
    assert_eq!(
        selected(Some(&settings), Some(GraphicsFeatures::CUBE_ARRAY_TEXTURES)),
        at(1)
    );
    assert_eq!(
        selected(Some(&settings), Some(GraphicsFeatures::MULTIVIEW)),
        at(0),
        "a level needs every feature it names"
    );
    assert_eq!(
        selected(
            Some(&settings),
            Some(GraphicsFeatures::CUBE_ARRAY_TEXTURES | GraphicsFeatures::MULTIVIEW)
        ),
        at(2)
    );
    assert_eq!(
        selected(Some(&settings), None),
        at(2),
        "an unknown device has every feature"
    );
    assert_eq!(
        selected(None, Some(GraphicsFeatures::empty())),
        at(2),
        "a level without settings needs no feature"
    );
    let demanding = pipeline_settings(
        levels
            .iter()
            .map(|_| AcaciaRenderQualityLevel::new().with_minimum_features(GraphicsFeatures::MULTIVIEW))
            .collect(),
    );
    assert_eq!(
        selected(Some(&demanding), Some(GraphicsFeatures::CUBE_ARRAY_TEXTURES)),
        (None, AssetReferenceResolution::ProjectDefault(base.id)),
        "with no level met, the settings' own renderers draw"
    );
}

#[test]
fn unsetting_a_level_returns_to_the_automatic_choice_at_the_next_frame() {
    let base = baked("base-3d", "acacia.render.renderer3d", &["acacia::bloom"]);
    let low = baked("low-3d", "acacia.render.renderer3d", &["acacia::tonemap"]);
    let high = baked("high-3d", "acacia.render.renderer3d", &["acacia::ssr"]);
    let manifest = RendererManifest {
        quality_levels: vec![level(&[&low], &[]), level(&[&high], &[])],
        ..manifest(&[&base, &low, &high], Some(&base), None)
    };
    let mut world = world_with_live_renderer();
    let levels = |world: &World| {
        let renderers = world.resource::<CameraRenderers>();
        (renderers.quality_level(), renderers.assembled_quality_level())
    };
    assemble_renderers(&mut world, &manifest).unwrap();
    assert_eq!(
        levels(&world),
        (None, Some(1)),
        "automatic selection takes the highest level"
    );

    world
        .resource_mut::<CameraRenderers>()
        .set_quality_level(Some(0))
        .unwrap();
    switch_quality_level(&mut world);
    assert_eq!(levels(&world), (Some(0), Some(0)));
    assemble_renderers(&mut world, &manifest).unwrap();
    assert_eq!(
        levels(&world),
        (Some(0), Some(0)),
        "the level set holds when the renderers assemble again"
    );
    assert_eq!(default_3d(&world), AssetReferenceResolution::ProjectDefault(low.id));

    world.resource_mut::<CameraRenderers>().set_quality_level(None).unwrap();
    assert_eq!(levels(&world), (None, Some(0)), "the switch waits for the next frame");
    switch_quality_level(&mut world);

    assert_eq!(levels(&world), (None, Some(1)));
    assert_eq!(default_3d(&world), AssetReferenceResolution::ProjectDefault(high.id));
    assert!(world.resource::<CameraRenderers>().pending_quality_switch().is_none());
}

#[test]
fn switching_assembles_again_at_the_start_of_the_next_frame_once() {
    let high = baked("high-3d", "acacia.render.renderer3d", &["acacia::bloom"]);
    let low = baked("low-3d", "acacia.render.renderer3d", &["acacia::tonemap"]);
    let manifest = RendererManifest {
        quality_levels: vec![level(&[&low], &[]), level(&[], &[])],
        ..manifest(&[&high, &low], Some(&high), None)
    };
    let mut world = World::new();
    world.insert_resource(AcaciaRenderer::new());
    let (registry, constructed) = counting_registry();
    world.insert_resource(registry);
    world.insert_resource(pipeline_settings(vec![
        AcaciaRenderQualityLevel::new().with_sample_count(1),
        AcaciaRenderQualityLevel::new(),
    ]));
    assemble_renderers(&mut world, &manifest).unwrap();
    let live = |world: &World| ids(&world.resource::<AcaciaRenderer>());
    let assemblies = |constructed: &AtomicUsize| constructed.load(Ordering::Relaxed);
    let after_boot = assemblies(&constructed);
    assert_eq!(live(&world), [("acacia::bloom", true)]);
    assert_eq!(world.resource::<RenderTargetSettings>().sample_count, 4);

    world
        .resource_mut::<CameraRenderers>()
        .set_quality_level(Some(0))
        .unwrap();
    assert_eq!(world.resource::<CameraRenderers>().quality_level(), Some(0));
    assert_eq!(
        live(&world),
        [("acacia::bloom", true)],
        "the switch waits for the next frame"
    );

    switch_quality_level(&mut world);
    let after_switch = assemblies(&constructed);
    assert!(after_switch > after_boot, "the switch assembles again");
    assert_eq!(live(&world), [("acacia::tonemap", true)]);
    assert_eq!(world.resource::<RenderTargetSettings>().sample_count, 1);

    switch_quality_level(&mut world);
    world
        .resource_mut::<CameraRenderers>()
        .set_quality_level(Some(0))
        .unwrap();
    switch_quality_level(&mut world);
    assert_eq!(
        assemblies(&constructed),
        after_switch,
        "a frame at the level set assembles nothing"
    );

    world.resource_mut::<CameraRenderers>().set_quality_level(None).unwrap();
    switch_quality_level(&mut world);
    let after_automatic = assemblies(&constructed);
    assert!(
        after_automatic > after_switch,
        "returning to automatic selection assembles again"
    );
    assert_eq!(live(&world), [("acacia::bloom", true)]);
    assert_eq!(
        world.resource::<RenderTargetSettings>().sample_count,
        4,
        "a level that sets nothing draws with the settings' own render target"
    );

    world
        .resource_mut::<CameraRenderers>()
        .set_quality_level(Some(1))
        .unwrap();
    switch_quality_level(&mut world);
    assert_eq!(world.resource::<CameraRenderers>().quality_level(), Some(1));
    world.resource_mut::<CameraRenderers>().set_quality_level(None).unwrap();
    switch_quality_level(&mut world);
    assert_eq!(
        assemblies(&constructed),
        after_automatic,
        "setting or leaving the level automatic selection drew at assembles nothing"
    );
    assert!(world.resource::<CameraRenderers>().pending_quality_switch().is_none());
}

#[test]
fn a_level_the_renderers_do_not_have_cannot_be_set() {
    let main = baked("main-3d", "acacia.render.renderer3d", &[]);
    let manifest = RendererManifest {
        quality_levels: vec![BakedQualityLevel::default()],
        ..manifest(&[&main], Some(&main), None)
    };
    let mut renderers = CameraRenderers::default();
    assert!(matches!(
        renderers.set_quality_level(Some(0)),
        Err(RenderConfigError::UnknownQualityLevel { level: 0, count: 0 })
    ));
    let mut world = world_with_live_renderer();
    assemble_renderers(&mut world, &manifest).unwrap();
    renderers = world.remove_resource::<CameraRenderers>().unwrap();

    let error = renderers.set_quality_level(Some(1)).unwrap_err();

    assert!(
        matches!(error, RenderConfigError::UnknownQualityLevel { level: 1, count: 1 }),
        "{error}"
    );
    assert_eq!(
        renderers.quality_level(),
        None,
        "a refused level leaves selection automatic"
    );
    assert!(renderers.pending_quality_switch().is_none());
}

#[test]
fn a_failed_switch_keeps_the_renderers_at_their_level() {
    let high = baked("high-3d", "acacia.render.renderer3d", &["acacia::bloom"]);
    let low = baked("low-3d", "acacia.render.renderer3d", &["acacia::tonemap"]);
    let manifest = RendererManifest {
        quality_levels: vec![level(&[&low], &[]), level(&[], &[])],
        ..manifest(&[&high, &low], Some(&high), None)
    };
    let mut world = world_with_live_renderer();
    assemble_renderers(&mut world, &manifest).unwrap();
    world
        .resource_mut::<CameraRenderers>()
        .set_quality_level(Some(0))
        .unwrap();
    world.remove_resource::<RenderFeatureConstructorRegistry>();

    switch_quality_level(&mut world);

    let renderers = world.resource::<CameraRenderers>();
    assert_eq!(
        renderers.quality_level(),
        None,
        "a failed switch sets selection back to automatic"
    );
    assert_eq!(renderers.assembled_quality_level(), Some(1));
    assert!(
        renderers.pending_quality_switch().is_none(),
        "a failed switch is not retried"
    );
    drop(renderers);
    assert_eq!(ids(&world.resource::<AcaciaRenderer>()), [("acacia::bloom", true)]);
}

#[test]
fn a_level_draws_each_renderer_it_substitutes_with_its_substitute() {
    let main = baked("main-3d", "acacia.render.renderer3d", &["acacia::bloom"]);
    let water = baked("water-3d", "acacia.render.renderer3d", &["acacia::ssr"]);
    let plain = baked("plain-3d", "acacia.render.renderer3d", &["acacia::tonemap"]);
    let assembled = |substitutions: &[(&BakedRenderer, &BakedRenderer)]| {
        let mut world = world_with_live_renderer();
        let manifest = RendererManifest {
            quality_levels: vec![level(&[], substitutions)],
            ..manifest(&[&main, &water, &plain], Some(&main), None)
        };
        assemble_renderers(&mut world, &manifest).unwrap();
        world
    };

    let world = assembled(&[(&water, &plain)]);
    let renderers = world.resource::<CameraRenderers>();
    assert_eq!(
        renderers.resolve(Some(water.id), Some(CameraSourceKind::Camera3D)),
        AssetReferenceResolution::Assigned(plain.id)
    );
    assert_eq!(
        renderers.resolve(Some(plain.id), Some(CameraSourceKind::Camera3D)),
        AssetReferenceResolution::Assigned(plain.id)
    );
    assert_eq!(
        renderers.resolve(None, Some(CameraSourceKind::Camera3D)),
        AssetReferenceResolution::ProjectDefault(main.id)
    );
    drop(renderers);

    let world = assembled(&[(&main, &plain)]);
    assert_eq!(
        default_3d(&world),
        AssetReferenceResolution::ProjectDefault(plain.id),
        "a substituted default draws with its substitute"
    );
    assert_eq!(ids(&world.resource::<AcaciaRenderer>()), [("acacia::tonemap", true)]);
}

#[test]
fn a_substitute_of_another_kind_is_an_error_that_changes_nothing() {
    let main = baked("main-3d", "acacia.render.renderer3d", &["acacia::bloom"]);
    let sprites = baked("sprites-2d", "acacia.render.renderer2d", &[]);
    let manifest = RendererManifest {
        quality_levels: vec![level(&[], &[(&main, &sprites)])],
        ..manifest(&[&main, &sprites], Some(&main), None)
    };
    let mut world = world_with_live_renderer();

    let error = assemble_renderers(&mut world, &manifest).expect_err("a substitute keeps the kind");

    assert!(
        matches!(
            error,
            RenderConfigError::SubstituteOfAnotherKind { renderer, substitute }
                if renderer == main.id && substitute == sprites.id
        ),
        "{error}"
    );
    assert!(world.get_resource::<CameraRenderers>().is_none());
    assert!(!world.resource::<AcaciaRenderer>().has_feature("acacia::bloom"));
}
