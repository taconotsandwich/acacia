//! A graph running in a world of its own, loaded the way a session loads it.

use acacia_core::Asset;
use acacia_curve::Ease;

use super::*;
use crate::graph::descriptor::encode_animation_graph_descriptor;
use crate::inspection::{AnimationPreview, AnimationPreviewError};
use crate::test_assets::add_asset_catalog;

struct Previewed {
    preview: AnimationPreview,
    expected_revision: u64,
    idle: AssetId,
    jump: AssetId,
}

fn publish_graph(server: &mut AssetServer, graph: AssetId, descriptor: &AnimationGraphDescriptor) {
    add_asset_catalog(
        server,
        &[(
            format!("project://assets/{graph}.acaciadata").as_str(),
            graph,
            AnimationGraph3D::TYPE_NAME,
        )],
    );
    server.load_from_bytes::<AnimationGraph3D>(graph, &encode_animation_graph_descriptor(descriptor));
}

fn publish_skeleton(server: &mut AssetServer) -> AssetId {
    let skeleton = AssetId::new();
    crate::test_assets::load(
        server,
        skeleton,
        &Skeleton3D::new(
            vec!["root".into()],
            vec![-1],
            vec![BoneTransform::IDENTITY],
            vec![Mat4::IDENTITY],
        ),
    );
    skeleton
}

fn previewed() -> Previewed {
    let graph = AssetId::new();
    let mut expected_revision = 0;
    let mut clips = [AssetId::NIL; 3];
    let preview = AnimationPreview::open(graph, |server| {
        let skeleton = publish_skeleton(server);
        clips = [
            ramp(server, skeleton, 1.0, LoopMode::Loop),
            ramp(server, skeleton, 0.5, LoopMode::Once),
            ramp(server, skeleton, 1.0, LoopMode::Loop),
        ];
        let authored = descriptor(skeleton, clips);
        expected_revision = compile_descriptor(&authored).unwrap().revision().unwrap();
        publish_graph(server, graph, &authored);
        Ok(())
    })
    .unwrap();
    Previewed {
        preview,
        expected_revision,
        idle: clips[0],
        jump: clips[1],
    }
}

fn clip_time(reading: &AnimatorInspection, clip: AssetId) -> Option<f32> {
    let found = reading.blending.clips.iter().find(|row| row.clip == clip);
    found.map(|row| row.time)
}

#[test]
fn a_preview_says_which_revision_of_which_graph_it_runs() {
    let mut scene = previewed();
    assert_eq!(scene.preview.revision(), scene.expected_revision);

    scene.preview.step(DT);

    let reading = scene.preview.inspection().unwrap();
    assert_eq!(reading.graph, scene.preview.graph());
    assert_eq!(reading.graph_revision, Some(scene.expected_revision));
}

#[test]
fn a_previewed_graph_moves_only_when_stepped() {
    let mut scene = previewed();
    assert!(
        scene.preview.inspection().is_none(),
        "nothing ran before the first step"
    );

    scene.preview.step(DT);
    scene.preview.step(DT);
    let first = scene.preview.inspection().unwrap().clone();
    let frame = scene.preview.frame();
    assert_eq!(clip_time(&first, scene.idle), Some(2.0 * DT));

    assert_eq!(scene.preview.inspection().unwrap(), first);
    assert_eq!(scene.preview.frame(), frame);

    scene.preview.step(0.0);
    assert_eq!(
        clip_time(&scene.preview.inspection().unwrap(), scene.idle),
        Some(2.0 * DT),
        "a step of no time moves no cursor"
    );
}

#[test]
fn a_preview_runs_what_it_is_told_to_play_through_to_its_end() {
    let mut scene = previewed();
    scene.preview.step(DT);
    let handle = scene.preview.animator_mut().play_state_target(
        JUMP,
        PlayStateOptions {
            fade: 0.0,
            curve: Ease::Linear,
            owner: PlaybackOwner::NONE,
            ..PlayStateOptions::default()
        },
    );

    scene.preview.step(DT);
    let reading = scene.preview.inspection().unwrap();
    let row = reading.playbacks.iter().find(|row| row.handle == handle);
    assert_eq!(row.unwrap().asset, Some(scene.jump));
    assert_eq!(row.unwrap().phase, PlaybackPhase::Playing);

    for _ in 0..5 {
        scene.preview.step(DT);
    }
    let events: Vec<_> = scene.preview.history().into_iter().map(|entry| entry.event).collect();
    assert!(events.contains(&PlaybackHistoryEvent::Started {
        handle,
        owner: PlaybackOwner::NONE,
        asset: Some(scene.jump),
    }));
    assert!(events.contains(&PlaybackHistoryEvent::Ended {
        handle,
        result: PlaybackResult::Completed,
    }));
}

#[test]
fn a_graph_that_was_never_imported_has_no_preview() {
    let graph = AssetId::new();
    let refused = AnimationPreview::open(graph, |_| Ok(())).map(|_| ()).unwrap_err();
    assert_eq!(refused, AnimationPreviewError::NotImported(graph));
}

#[test]
fn assets_that_cannot_be_mounted_are_reported() {
    let refused = AnimationPreview::open(AssetId::new(), |_| Err("no store".into()))
        .map(|_| ())
        .unwrap_err();
    assert!(
        matches!(&refused, AnimationPreviewError::Mount(source) if source.to_string() == "no store"),
        "{refused:?}"
    );
    assert!(std::error::Error::source(&refused).is_some());
}

#[test]
fn a_graph_without_its_skeleton_says_which_asset_is_missing() {
    let graph = AssetId::new();
    let skeleton = AssetId::new();
    let refused = AnimationPreview::open(graph, |server| {
        let authored = descriptor(skeleton, [AssetId::new(), AssetId::new(), AssetId::new()]);
        publish_graph(server, graph, &authored);
        Ok(())
    })
    .map(|_| ())
    .unwrap_err();
    assert!(
        matches!(
            &refused,
            AnimationPreviewError::NotImported(asset)
                | AnimationPreviewError::AssetLoad { asset, .. } if *asset == skeleton || *asset == graph
        ),
        "{refused:?}"
    );
}

#[test]
fn an_editor_can_hold_a_preview() {
    fn assert_send<T: Send>() {}
    assert_send::<AnimationPreview>();
}
