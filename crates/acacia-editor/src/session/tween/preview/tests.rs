use super::*;
use crate::state::{NewNodeParent, NodeDimension};
use acacia_tween::TweenTarget;
use glam::Vec3;

#[test]
fn inspector_bindings_are_session_owned_typed_and_revision_checked() {
    let temp = tempfile::tempdir().unwrap();
    std::fs::create_dir(temp.path().join("assets")).unwrap();
    std::fs::write(
        temp.path().join("acacia.toml"),
        "[engine.packages]\nenabled = [\"acacia-tweening\"]\n",
    )
    .unwrap();
    let (mut session, _) = EditorSession::open_project(temp.path()).unwrap();
    let result = session.new_world(None);
    assert!(result.is_success(), "{}", result.message);
    let (result, node_id) = session.create_node_with_options(
        Some("Hero"),
        NewNodeParent::TopLevel,
        None,
        NodeDimension::D3,
    );
    assert!(result.is_success(), "{}", result.message);
    let node_id = node_id.unwrap();
    let (result, path) = session.create_tween("Move");
    assert!(result.is_success(), "{}", result.message);
    let file = temp.path().join(path.as_ref().unwrap());
    let asset_id = session
        .snapshot()
        .assets
        .iter()
        .find(|asset| Some(&asset.path) == path.as_ref())
        .unwrap()
        .id
        .clone();
    let clip = TweenClip::to(
        TweenTarget::<Vec3>::named("position").unwrap(),
        Vec3::ONE,
        1.,
        Default::default(),
    )
    .unwrap();
    assert!(
        session
            .tween_insert_clip(&asset_id, 0, 0., &clip)
            .is_success()
    );
    assert!(session.select_asset(&asset_id).is_success());
    let snapshot = session.snapshot();
    let revision = snapshot.timeline_panel.as_ref().unwrap().revision.clone();
    assert!(!snapshot.timeline_panel.unwrap().playback_enabled);
    let fields = snapshot
        .inspector_sections
        .iter()
        .find(|section| section.title == "Tween")
        .unwrap()
        .fields
        .clone();
    let node = fields
        .iter()
        .find(|field| field.name == "Preview position: Node")
        .unwrap();
    let key = node.field_key.clone();
    let choice = node
        .enum_variants
        .iter()
        .find(|value| value.contains(&node_id))
        .unwrap();
    let before = std::fs::read(&file).unwrap();
    let dirty = session.snapshot().dirty_state;
    assert!(session.tween_preview_request(&revision).is_err());
    let result = session.set_asset_field(&asset_id, &key, choice);
    assert!(result.is_success(), "{}", result.message);
    assert_eq!(std::fs::read(&file).unwrap(), before);
    assert_eq!(session.snapshot().dirty_state, dirty);
    assert!(session.snapshot().timeline_panel.unwrap().playback_enabled);
    let (loaded, bindings) = session.tween_preview_request(&revision).unwrap();
    assert_eq!(loaded.duration(), 1.);
    assert_eq!(bindings[0].name, "position");
    assert_eq!(bindings[0].node_id, node_id);
    assert_eq!(bindings[0].target.label(), "Local position 3D");
    let target_key = key.strip_suffix(":node").unwrap().to_string() + ":target";
    assert!(
        !session
            .set_asset_field(&asset_id, &target_key, "Local rotation 2D")
            .is_success()
    );
    assert!(
        !session
            .set_asset_field(&asset_id, &key, "missing")
            .is_success()
    );
    assert!(
        session
            .tween_insert_clip(&asset_id, 0, 2., &TweenClip::delay(1.).unwrap())
            .is_success()
    );
    assert!(
        !session
            .set_asset_field(&asset_id, &key, choice)
            .is_success()
    );
    assert!(session.tween_preview_request(&revision).is_err());
    let latest = session.snapshot().timeline_panel.unwrap().revision;
    assert_eq!(
        session.tween_preview_request(&latest).unwrap().1[0].node_id,
        node_id
    );
}
