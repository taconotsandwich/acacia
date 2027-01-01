use super::*;
use crate::session::TweenEditing;
use acacia_core::Vector3;
use acacia_editor::session::AssetCreation;
use acacia_editor::state::{NewNodeParent, NodeDimension};
use acacia_tween::TweenTarget;

#[test]
fn inspector_bindings_are_session_owned_typed_and_revision_checked() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    std::fs::create_dir(temp.path().join("assets")).unwrap();
    std::fs::write(
        temp.path().join("test-project.acaprj"),
        "[engine.packages]\nenabled = [\"acacia-tweening\"]\n",
    )
    .unwrap();
    let (mut session, _) = EditorSession::open_project(temp.path(), None).unwrap();
    let result = session.new_world(None);
    assert!(result.is_success(), "{}", result.message);
    let (result, node_id) =
        session.create_node_with_options(Some("Hero"), NewNodeParent::TopLevel, None, NodeDimension::D3);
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
        TweenTarget::<Vector3>::named("position").unwrap(),
        Vector3::ONE,
        1.,
        Default::default(),
    )
    .unwrap();
    assert!(session.tween_insert_clip(&asset_id, 0, 0., &clip).is_success());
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
    assert!(!session.set_asset_field(&asset_id, &key, "missing").is_success());
    assert!(
        session
            .tween_insert_clip(&asset_id, 0, 2., &TweenClip::delay(1.).unwrap())
            .is_success()
    );
    assert!(!session.set_asset_field(&asset_id, &key, choice).is_success());
    assert!(session.tween_preview_request(&revision).is_err());
    let latest = session.snapshot().timeline_panel.unwrap().revision;
    assert_eq!(session.tween_preview_request(&latest).unwrap().1[0].node_id, node_id);
    let published = session.publish_snapshot();
    std::fs::remove_file(&file).unwrap();
    let rebuilt = session.snapshot_from_published_files();
    assert_eq!(rebuilt.timeline_panel, published.timeline_panel);
    assert_eq!(rebuilt.inspector_fields, published.inspector_fields);
    assert_eq!(rebuilt.inspector_sections, published.inspector_sections);
}

#[test]
fn subsystem_preview_fields_require_complete_bindings_without_editing_the_asset() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    std::fs::create_dir(temp.path().join("assets")).unwrap();
    std::fs::write(
        temp.path().join("test-project.acaprj"),
        "[engine.packages]\nenabled = [\"acacia-tweening\"]\n",
    )
    .unwrap();
    let (mut session, _) = EditorSession::open_project(temp.path(), None).unwrap();
    assert!(session.new_world(None).is_success());
    let (_, node) = session.create_node_with_options(Some("Preview"), NewNodeParent::TopLevel, None, NodeDimension::D3);
    let node = node.unwrap();
    assert!(session.create_and_select_asset(AssetCreation::Tween).is_success());
    let id = session.snapshot().selected_asset_id;
    assert!(session.tween_compose(&id, 0, "Float", "Append", 0.).is_success());
    let snapshot = session.snapshot();
    let file = temp
        .path()
        .join(&snapshot.assets.iter().find(|asset| asset.id == id).unwrap().path);
    let before = std::fs::read(&file).unwrap();
    let revision = snapshot.timeline_panel.unwrap().revision;
    fn set(session: &mut EditorSession, asset: &str, name: &str, value: &str) {
        let snapshot = session.snapshot();
        let key = &snapshot
            .inspector_fields
            .iter()
            .find(|field| field.name == format!("Preview value: {name}"))
            .unwrap()
            .field_key;
        let result = session.set_asset_field(asset, key, value);
        assert!(result.is_success(), "{result:?}");
    }
    set(&mut session, &id, "Node", &node);
    set(&mut session, &id, "Target", "Component field");
    assert!(session.tween_preview_request(&revision).is_err());
    set(&mut session, &id, "Component", "Light");
    assert!(session.tween_preview_request(&revision).is_err());
    set(&mut session, &id, "Field", "intensity");
    let (_, bindings) = session.tween_preview_request(&revision).unwrap();
    assert!(matches!(
        &bindings[0].target,
        TweenPreviewTarget::Component {
            component,
            field,
            kind: acacia_value::ValueShape::Float
        } if component == "Light" && field == "intensity"
    ));
    set(&mut session, &id, "Target", "Renderer material");
    assert!(session.tween_preview_request(&revision).is_err());
    set(&mut session, &id, "Parameter", "roughness");
    assert!(session.tween_preview_request(&revision).is_ok());
    assert_eq!(std::fs::read(&file).unwrap(), before);
}

#[test]
fn creating_a_tween_is_one_undo_step() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    std::fs::create_dir(temp.path().join("assets")).unwrap();
    std::fs::write(
        temp.path().join("test-project.acaprj"),
        "[engine.packages]\nenabled = [\"acacia-tweening\"]\n",
    )
    .unwrap();
    let (mut session, _) = EditorSession::open_project(temp.path(), None).unwrap();
    acacia_editor::session::fixture::assert_creation_is_one_undo_step(&mut session, |session| {
        session.create_and_select_asset(AssetCreation::Tween)
    });
}
