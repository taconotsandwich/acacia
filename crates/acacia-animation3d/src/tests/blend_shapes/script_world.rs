use acacia_app::{App, MinimalPlugins};
use acacia_core::{Asset, AssetId, AssetState, Entity};
use acacia_loader::{AssetServer, Handle};
use acacia_render3d::SkinnedMeshRenderer;
use acacia_script_host::test_harness::ScriptHarness;

use crate::blend_shapes::{BlendShapeError, BlendShapes};
use crate::engine::morph_target_data_new;
use crate::morph::{MorphTarget, MorphTargetData, MorphTargetLoader, MorphTargetRef, ScriptedMorphWeights};
use crate::runtime_plugin::AnimationRuntimePlugin;

fn two_shapes() -> MorphTargetData {
    let targets = ["smile", "blink"]
        .into_iter()
        .map(|name| MorphTarget {
            name: name.to_owned(),
            default_weight: 0.0,
            position_deltas: vec![[0.0; 3]],
            normal_deltas: vec![[0.0; 3]],
        })
        .collect();
    morph_target_data_new(1, targets)
}

fn server() -> AssetServer {
    let mut server = AssetServer::new();
    server.register_loader(MorphTargetLoader);
    server
}

/// A harness over `server` with a skinned node whose reference holds `morphs`.
/// The world is the one `AnimationRuntimePlugin` builds, so the node has the
/// components the plugin requires beside the reference.
fn skinned_scene(server: AssetServer, morphs: Handle<MorphTargetData>) -> (ScriptHarness, Entity) {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(AnimationRuntimePlugin);
    let mut harness = ScriptHarness::from_app(app);
    harness.insert_resource(server);
    let node = harness.spawn();
    harness.add_component(node, SkinnedMeshRenderer::default());
    harness.add_component(node, MorphTargetRef { morphs });
    (harness, node)
}

/// A skinned node whose morph target asset has loaded with [`two_shapes`].
fn loaded_scene() -> (ScriptHarness, Entity) {
    let mut server = server();
    let morphs = crate::test_assets::load(&mut server, AssetId::new(), &two_shapes());
    skinned_scene(server, morphs)
}

/// The scripted weights of `node`, as stored, read from a callback on `from`.
fn stored_weights(harness: &mut ScriptHarness, from: Entity, node: Entity) -> Option<Vec<(String, f32)>> {
    harness.ctx(from, |ctx| {
        ctx.get_on::<ScriptedMorphWeights>(node)
            .map(|weights| weights.weights.clone())
    })
}

#[test]
fn a_loaded_asset_answers_count_names_and_indices() {
    let (mut harness, node) = loaded_scene();

    let read = harness.ctx(node, |ctx| {
        (
            BlendShapes::count(ctx, node),
            BlendShapes::state(ctx, node),
            BlendShapes::is_ready(ctx, node),
            BlendShapes::name(ctx, node, 0),
            BlendShapes::name(ctx, node, 1),
            BlendShapes::name(ctx, node, 2),
            BlendShapes::find(ctx, node, "blink"),
            BlendShapes::find(ctx, node, "frown"),
        )
    });

    assert_eq!(
        read,
        (
            Ok(2),
            Ok(AssetState::Loaded),
            true,
            Ok(Some("smile".to_owned())),
            Ok(Some("blink".to_owned())),
            Ok(None),
            Ok(Some(1)),
            Ok(None),
        )
    );
}

#[test]
fn every_call_refuses_a_node_that_is_dead_unskinned_or_without_targets() {
    let (mut harness, skinned) = loaded_scene();
    let dead = harness.spawn();
    harness.destroy(dead);
    let unskinned = harness.spawn();
    harness.add_component(
        unskinned,
        MorphTargetRef {
            morphs: Handle::new(AssetId::new()),
        },
    );
    let untargeted = harness.spawn();
    harness.add_component(untargeted, SkinnedMeshRenderer::default());

    for (node, error, stored) in [
        (dead, BlendShapeError::DeadNode, None),
        (unskinned, BlendShapeError::MissingRenderer, Some(Vec::new())),
        (untargeted, BlendShapeError::MissingTargets, None),
    ] {
        let refused = harness.ctx(skinned, |ctx| {
            (
                BlendShapes::count(ctx, node),
                BlendShapes::state(ctx, node),
                BlendShapes::is_ready(ctx, node),
                BlendShapes::name(ctx, node, 0),
                BlendShapes::find(ctx, node, "smile"),
                BlendShapes::set_weight(ctx, node, "smile", 0.5),
                BlendShapes::weight(ctx, node, "smile"),
                BlendShapes::set_weight_index(ctx, node, 0, 0.5),
                BlendShapes::weight_index(ctx, node, 0),
                BlendShapes::clear_weights(ctx, node),
            )
        });
        assert_eq!(
            refused,
            (
                Err(error),
                Err(error),
                false,
                Err(error),
                Err(error),
                Err(error),
                Err(error),
                Err(error),
                Err(error),
                Err(error),
            ),
            "{error:?}"
        );
        assert_eq!(stored_weights(&mut harness, skinned, node), stored, "{error:?}");
    }
}

#[test]
fn the_first_weight_of_a_node_reads_back_in_the_callback_that_set_it() {
    let (mut harness, node) = loaded_scene();
    let by_name = harness.ctx(node, |ctx| {
        (
            BlendShapes::set_weight(ctx, node, "smile", 0.75),
            BlendShapes::weight(ctx, node, "smile"),
            BlendShapes::weight_index(ctx, node, 0),
        )
    });
    assert_eq!(by_name, (Ok(()), Ok(0.75), Ok(0.75)));

    let (mut harness, node) = loaded_scene();
    let by_index = harness.ctx(node, |ctx| {
        (
            BlendShapes::set_weight_index(ctx, node, 1, 0.5),
            BlendShapes::weight_index(ctx, node, 1),
            BlendShapes::weight(ctx, node, "blink"),
        )
    });
    assert_eq!(by_index, (Ok(()), Ok(0.5), Ok(0.5)));
}

#[test]
fn weights_are_set_read_and_cleared_by_name_and_by_index() {
    let (mut harness, node) = loaded_scene();

    let first = harness.ctx(node, |ctx| {
        (
            BlendShapes::weight(ctx, node, "smile"),
            BlendShapes::set_weight(ctx, node, "smile", 0.75),
        )
    });
    assert_eq!(first, (Ok(0.0), Ok(())));

    let second = harness.ctx(node, |ctx| {
        (
            BlendShapes::weight(ctx, node, "smile"),
            BlendShapes::weight_index(ctx, node, 0),
            BlendShapes::set_weight_index(ctx, node, 1, 1.0),
            BlendShapes::weight(ctx, node, "blink"),
            BlendShapes::weight_index(ctx, node, 1),
            BlendShapes::set_weight(ctx, node, "smile", 0.0),
            BlendShapes::weight(ctx, node, "smile"),
        )
    });
    assert_eq!(second, (Ok(0.75), Ok(0.75), Ok(()), Ok(1.0), Ok(1.0), Ok(()), Ok(0.0)));
    assert_eq!(
        stored_weights(&mut harness, node, node),
        Some(vec![("smile".to_owned(), 0.0), ("blink".to_owned(), 1.0)])
    );

    let cleared = harness.ctx(node, |ctx| {
        (
            BlendShapes::clear_weights(ctx, node),
            BlendShapes::weight(ctx, node, "blink"),
        )
    });
    assert_eq!(cleared, (Ok(()), Ok(0.0)));
    assert_eq!(stored_weights(&mut harness, node, node), Some(Vec::new()));
}

#[test]
fn a_loaded_asset_refuses_bad_weights_unknown_names_and_indices_past_its_end() {
    let (mut harness, node) = loaded_scene();
    harness.ctx(node, |ctx| BlendShapes::set_weight(ctx, node, "smile", 0.25).unwrap());

    let refused = harness.ctx(node, |ctx| {
        (
            [-0.1, 1.1, f32::NAN, f32::INFINITY].map(|weight| BlendShapes::set_weight(ctx, node, "smile", weight)),
            [-0.1, 1.1, f32::NAN, f32::INFINITY].map(|weight| BlendShapes::set_weight_index(ctx, node, 0, weight)),
            BlendShapes::set_weight(ctx, node, "smil", 0.5),
            BlendShapes::weight(ctx, node, "smil"),
            BlendShapes::set_weight_index(ctx, node, 2, 0.5),
            BlendShapes::weight_index(ctx, node, 2),
        )
    });

    assert_eq!(
        refused,
        (
            [Err(BlendShapeError::WeightOutOfRange); 4],
            [Err(BlendShapeError::WeightOutOfRange); 4],
            Err(BlendShapeError::UnknownShape),
            Err(BlendShapeError::UnknownShape),
            Err(BlendShapeError::IndexOutOfRange),
            Err(BlendShapeError::IndexOutOfRange),
        )
    );
    assert_eq!(
        stored_weights(&mut harness, node, node),
        Some(vec![("smile".to_owned(), 0.25)])
    );
}

#[test]
fn an_unassigned_reference_reads_as_missing_and_still_keeps_weights() {
    let (mut harness, node) = skinned_scene(server(), Handle::new(AssetId::NIL));

    let read = harness.ctx(node, |ctx| {
        (
            BlendShapes::state(ctx, node),
            BlendShapes::is_ready(ctx, node),
            BlendShapes::count(ctx, node),
            BlendShapes::name(ctx, node, 0),
            BlendShapes::find(ctx, node, "smile"),
            BlendShapes::set_weight_index(ctx, node, 0, 0.5),
            BlendShapes::weight_index(ctx, node, 0),
            BlendShapes::set_weight(ctx, node, "any name at all", 0.5),
            BlendShapes::set_weight(ctx, node, "any name at all", 2.0),
        )
    });

    let unassigned = BlendShapeError::UnassignedTargets;
    assert_eq!(
        read,
        (
            Ok(AssetState::Missing),
            false,
            Err(unassigned),
            Err(unassigned),
            Err(unassigned),
            Err(unassigned),
            Err(unassigned),
            Ok(()),
            Err(BlendShapeError::WeightOutOfRange),
        )
    );
    assert_eq!(
        harness.ctx(node, |ctx| BlendShapes::weight(ctx, node, "any name at all")),
        Ok(0.5)
    );
}

#[test]
fn an_asset_the_catalog_lacks_reads_as_missing() {
    let (mut harness, node) = skinned_scene(server(), Handle::new(AssetId::new()));

    let read = harness.ctx(node, |ctx| {
        (
            BlendShapes::state(ctx, node),
            BlendShapes::count(ctx, node),
            BlendShapes::set_weight_index(ctx, node, 0, 0.5),
        )
    });

    assert_eq!(
        read,
        (
            Ok(AssetState::Missing),
            Err(BlendShapeError::UncatalogedTargets),
            Err(BlendShapeError::UncatalogedTargets),
        )
    );
}

#[test]
fn an_asset_that_failed_to_load_is_unreadable_and_still_keeps_weights() {
    let mut server = server();
    let id = AssetId::new();
    crate::test_assets::add_asset_catalog(
        &mut server,
        &[("project://morphs.acaciadata", id, MorphTargetData::TYPE_NAME)],
    );
    let morphs = server.load_from_bytes::<MorphTargetData>(id, b"not a morph target asset");
    server.process_dependencies();
    assert_eq!(morphs.state(), AssetState::Failed);
    let (mut harness, node) = skinned_scene(server, morphs);

    let read = harness.ctx(node, |ctx| {
        (
            BlendShapes::state(ctx, node),
            BlendShapes::is_ready(ctx, node),
            BlendShapes::count(ctx, node),
            BlendShapes::find(ctx, node, "smile"),
            BlendShapes::weight_index(ctx, node, 0),
            BlendShapes::set_weight(ctx, node, "smile", 1.0),
        )
    });

    let unreadable = BlendShapeError::TargetsUnreadable;
    assert_eq!(
        read,
        (
            Ok(AssetState::Failed),
            false,
            Err(unreadable),
            Err(unreadable),
            Err(unreadable),
            Ok(()),
        )
    );
    assert_eq!(
        stored_weights(&mut harness, node, node),
        Some(vec![("smile".to_owned(), 1.0)])
    );
}
