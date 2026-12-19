//! Assembly composes the same renderers whatever order the plugins
//! registered in, and again on every call.

use super::*;

const LIVE: [&str; 2] = ["acacia::tonemap", "acacia::composite"];
const AUTHORED: [&str; 3] = ["acacia::bloom", "acacia::tonemap", "acacia::sprites"];

fn insert_vfx(pipeline: &mut AcaciaRenderer) {
    if !pipeline.has_feature("acacia::vfx") {
        pipeline.add_feature(presence("acacia::vfx"));
    }
}

/// A world whose plugins registered their features, constructors and kind
/// contributions in the order `reversed` picks.
fn registered(reversed: bool) -> World {
    let mut world = World::new();
    let mut live = AcaciaRenderer::new();
    let mut features = LIVE.to_vec();
    let mut constructors = AUTHORED.to_vec();
    if reversed {
        features.reverse();
        constructors.reverse();
    }
    for id in features {
        live.add_feature(presence(id));
    }
    world.insert_resource(live);
    world.insert_resource(presence_registry(&constructors));
    let mut renderers = CameraRenderers::default();
    let mut chain = AcaciaRenderer::new();
    chain.add_feature(presence("acacia::sprites"));
    if reversed {
        renderers.insert_kind(CameraSourceKind::Camera2D, chain);
        renderers.register_kind_initializer(CameraSourceKind::Camera2D, insert_vfx);
    } else {
        renderers.register_kind_initializer(CameraSourceKind::Camera2D, insert_vfx);
        renderers.insert_kind(CameraSourceKind::Camera2D, chain);
    }
    world.insert_resource(renderers);
    world
}

struct Renderers {
    main: BakedRenderer,
    bloom: BakedRenderer,
    sprites: BakedRenderer,
    other_2d: BakedRenderer,
}

fn renderers() -> Renderers {
    Renderers {
        main: baked("main-3d", "AcaciaRenderer3DAsset", &["acacia::tonemap"]),
        bloom: baked("bloom-3d", "AcaciaRenderer3DAsset", &["acacia::bloom"]),
        sprites: baked("default-2d", "AcaciaRenderer2DAsset", &["acacia::sprites"]),
        other_2d: baked("other-2d", "AcaciaRenderer2DAsset", &["acacia::bloom"]),
    }
}

fn project_manifest(renderers: &Renderers) -> RendererManifest {
    manifest(
        &[
            &renderers.main,
            &renderers.bloom,
            &renderers.sprites,
            &renderers.other_2d,
        ],
        Some(&renderers.main),
        Some(&renderers.sprites),
    )
}

type Snapshot = Vec<(String, Vec<(&'static str, bool)>)>;

/// Every renderer of `world`, by name, with its features in drawing order.
fn snapshot(world: &World, renderers: &Renderers) -> Snapshot {
    let camera = world.resource::<CameraRenderers>();
    let mut snapshot = vec![("live".to_owned(), ids(&world.resource::<AcaciaRenderer>()))];
    for kind in KINDS {
        if let Some(pipeline) = camera.kind_renderer(kind) {
            snapshot.push((format!("{kind:?}"), ids(pipeline)));
        }
        snapshot.push((format!("{kind:?} default"), Vec::new()));
        if let AssetReferenceResolution::ProjectDefault(id) = camera.resolve(None, Some(kind)) {
            snapshot.last_mut().unwrap().0 = format!("{kind:?} default {}", id.value());
        }
    }
    for renderer in [
        &renderers.main,
        &renderers.bloom,
        &renderers.sprites,
        &renderers.other_2d,
    ] {
        if let Some(pipeline) = camera.renderer(renderer.id) {
            snapshot.push((format!("{}", renderer.id.value()), ids(pipeline)));
        }
    }
    snapshot
}

#[test]
fn the_assembled_renderers_do_not_depend_on_plugin_order() {
    let baked = renderers();
    let manifest = project_manifest(&baked);
    let mut forward = registered(false);
    let mut reversed = registered(true);

    assemble_renderers(&mut forward, &manifest).unwrap();
    assemble_renderers(&mut reversed, &manifest).unwrap();

    let assembled = snapshot(&forward, &baked);
    assert_eq!(assembled, snapshot(&reversed, &baked));
    assert_eq!(
        assembled[0].1,
        [("acacia::composite", true), ("acacia::tonemap", true)],
        "features draw by event, order and id"
    );
    assert_eq!(
        assembled[2],
        (
            "Camera2D".to_owned(),
            vec![("acacia::sprites", true), ("acacia::vfx", true)]
        )
    );
}

#[test]
fn a_second_assembly_rebuilds_from_the_registrations_and_the_manifest() {
    let baked = renderers();
    let full = project_manifest(&baked);
    let only_main = manifest(&[&baked.main], Some(&baked.main), None);
    let mut world = registered(false);

    assemble_renderers(&mut world, &full).unwrap();
    let first = snapshot(&world, &baked);
    world
        .resource_mut::<AcaciaRenderer>()
        .set_feature_enabled("acacia::tonemap", false);
    assemble_renderers(&mut world, &full).unwrap();
    assert_eq!(
        snapshot(&world, &baked),
        first,
        "a second call gives the same renderers"
    );

    assemble_renderers(&mut world, &only_main).unwrap();
    let mut fresh = registered(false);
    assemble_renderers(&mut fresh, &only_main).unwrap();
    assert_eq!(
        snapshot(&world, &baked),
        snapshot(&fresh, &baked),
        "a call with another manifest composes as if it were the first"
    );
}
