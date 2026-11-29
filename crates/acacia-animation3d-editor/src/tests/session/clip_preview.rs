use acacia_animation3d::{AnimationClip3D, Skeleton};
use acacia_core::{Asset, AssetId};

use crate::clip_preview::ClipPreviewSnapshot;
use crate::presentation::clip_preview::clip_preview_stale;

use super::*;
use acacia_editor::session::fixture::{FixtureBackend, play_session};

use crate::test_rig as rig;

/// Import a rig into the session's project. Returns its clip and skeleton.
pub(super) fn import_rig(
    session: &mut EditorSession,
    project_dir: &std::path::Path,
    name: &str,
) -> (AssetId, AssetId) {
    enable_test_engine_package(project_dir, "acacia-animation3d");
    enable_test_engine_package(project_dir, "acacia-import-gltf");
    session.reload_packages().unwrap();
    rig::write_rig(&project_dir.join("assets"), name, 1.0);
    let imported = session.import_asset(&format!("assets/{name}.gltf"));
    assert!(imported.is_success(), "{imported:?}");
    let id_of = |kind: &str| {
        let assets = session.snapshot().assets;
        let asset = assets
            .iter()
            .find(|asset| asset.kind == kind && asset.path.contains(&format!("/{name}.")))
            .unwrap();
        asset.id.parse::<AssetId>().unwrap()
    };
    (
        id_of(AnimationClip3D::TYPE_NAME),
        id_of(Skeleton::TYPE_NAME),
    )
}

pub(super) fn open_clip(session: &mut EditorSession, clip: AssetId) {
    assert!(session.select_asset(&clip.to_string()).is_success());
    session.sync_clip_preview();
}

pub(super) fn preview(session: &EditorSession) -> ClipPreviewSnapshot {
    session
        .snapshot()
        .extensions
        .get::<ClipPreviewSnapshot>()
        .cloned()
        .unwrap()
}

#[test]
fn play_closes_the_preview_and_it_opens_again_once_play_stops() {
    crate::initialize_editor_registry();
    let (temp, mut session) = play_session(FixtureBackend::default());
    let project_dir = temp.path().join("play-project");
    let (clip, _) = import_rig(&mut session, &project_dir, "hero");
    open_clip(&mut session, clip);
    assert_eq!(session.preview_owners().len(), 1);

    session.enter_play_mode().unwrap();
    assert!(session.preview_owners().is_empty());
    assert!(!clip_preview_stale(&session.snapshot()));
    session.sync_clip_preview();
    assert!(session.preview_owners().is_empty(), "Play owns the runtime");

    session.exit_play_mode().unwrap();
    assert!(clip_preview_stale(&session.snapshot()));
    session.sync_clip_preview();
    assert_eq!(session.preview_owners().len(), 1);
    assert_eq!(preview(&session).asset_id, clip.to_string());
}

#[test]
fn switching_project_ends_the_preview() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let (first, second) = (temp.path().join("first"), temp.path().join("second"));
    let (mut session, _) = EditorSession::create_project(&first, None).unwrap();
    EditorSession::create_project(&second, None).unwrap();
    let (clip, _) = import_rig(&mut session, &first, "hero");
    open_clip(&mut session, clip);
    assert_eq!(session.preview_owners().len(), 1);

    session.replace_project(&second).unwrap();

    assert!(session.preview_owners().is_empty());
    assert!(
        session
            .snapshot()
            .extensions
            .get::<ClipPreviewSnapshot>()
            .is_none()
    );
}

#[test]
fn replacing_the_skeleton_alone_reaches_a_clip_authored_for_it() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let (_, skeleton) = import_rig(&mut session, &project_dir, "hero");
    std::fs::write(
        project_dir.join("assets/walk.acaciadata"),
        format!(
            r#"type = "acacia.animation3d.animationclip3d"
schema = "acacia.animation_clip_3d.v1"
duration = 1.0
sample_rate = 30.0
skeleton = "{skeleton}"
"#
        ),
    )
    .unwrap();
    assert!(
        session
            .register_asset("assets/walk.acaciadata")
            .is_success()
    );
    assert!(session.import_asset("assets/walk.acaciadata").is_success());
    let authored = session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/walk.acaciadata")
        .unwrap()
        .id
        .parse::<AssetId>()
        .unwrap();
    open_clip(&mut session, authored);
    let owners = session.preview_owners();
    let bones =
        |preview: &ClipPreviewSnapshot| preview.facts.skeleton.as_ref().unwrap().bones.len();
    assert_eq!(bones(&preview(&session)), 2);

    let source = project_dir.join("assets/hero.gltf");
    let mut gltf: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&source).unwrap()).unwrap();
    gltf["nodes"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({"name": "hip"}));
    gltf["nodes"][1]["children"] = serde_json::json!([3, 2]);
    gltf["skins"][0]["joints"] = serde_json::json!([1, 3, 2]);
    gltf["skins"][0]
        .as_object_mut()
        .unwrap()
        .remove("inverseBindMatrices");
    std::fs::write(&source, serde_json::to_vec_pretty(&gltf).unwrap()).unwrap();
    let reimported = session.reimport_asset(&skeleton.to_string());
    assert!(reimported.is_success(), "{reimported:?}");

    assert_eq!(session.preview_owners(), owners);
    assert_eq!(bones(&preview(&session)), 3);
}

#[test]
fn a_reimported_source_reaches_every_clip_preview_it_produced() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let (clip, _) = import_rig(&mut session, &project_dir, "hero");
    open_clip(&mut session, clip);
    let revision = preview(&session).revision;
    let imported = session.import_asset_with_options("assets/hero.gltf", true);
    assert!(imported.is_success(), "{imported:?}");
    assert!(preview(&session).revision > revision);
}

#[test]
fn a_preview_skeleton_that_leaves_the_project_gives_way_to_the_clips_own() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let (clip, own) = import_rig(&mut session, &project_dir, "hero");
    let (_, guest) = import_rig(&mut session, &project_dir, "guest");
    open_clip(&mut session, clip);
    while preview(&session).facts.skeleton_id != Some(guest) {
        session.cycle_clip_preview_skeleton();
    }
    assert!(preview(&session).frame.pose.is_err());

    let guest_source = session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/guest.gltf")
        .unwrap()
        .id
        .clone();
    assert!(session.delete_asset(&guest_source).is_success());

    let after = preview(&session);
    assert_eq!(after.facts.skeleton_id, Some(own));
    assert!(after.frame.pose.is_ok());
    assert!(
        after.notices[0].starts_with("Preview skeleton "),
        "{:?}",
        after.notices
    );
}
