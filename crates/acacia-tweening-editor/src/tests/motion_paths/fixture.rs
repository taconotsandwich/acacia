//! A project with a tween open whose position target is bound to a node:
//! the session the motion path tests drive.

use acacia_core::engine::ToScript;
use acacia_editor::session::{AssetCreation, EditorSession};
use acacia_editor::state::{NewNodeParent, NodeDimension};
use acacia_tween::{TweenClip, TweenSettings, TweenTarget};
use glam::Vec3;

use crate::motion_paths::TweenMotionView;
use crate::session::TweenEditing;

pub(crate) struct Fixture {
    pub session: EditorSession,
    pub file: std::path::PathBuf,
    pub asset_id: String,
    /// The node the tween's `position` target is bound to.
    pub node: String,
    _project: tempfile::TempDir,
}

/// A project whose tween moves a bound node's position to (1, 2, 3) over a
/// second.
pub(crate) fn fixture() -> Fixture {
    moving_to(Vec3::new(1.0, 2.0, 3.0), 1.0, TweenSettings::default())
}

/// A project whose open tween moves the node `Hero` from where it stands to
/// `to` over `duration` seconds with `settings`, its `position` target
/// bound to the node's local position.
pub(crate) fn moving_to(to: Vec3, duration: f64, settings: TweenSettings) -> Fixture {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    std::fs::create_dir(project.path().join("assets")).unwrap();
    std::fs::write(
        project.path().join("test-project.acaprj"),
        "[engine.packages]\nenabled = [\"acacia-tweening\"]\n",
    )
    .unwrap();
    let (mut session, _) = EditorSession::open_project(project.path(), None).unwrap();
    assert!(session.new_world(None).is_success());
    let (_, node) = session.create_node_with_options(Some("Hero"), NewNodeParent::TopLevel, None, NodeDimension::D3);
    let node = node.unwrap();
    assert!(session.create_and_select_asset(AssetCreation::Tween).is_success());
    let snapshot = session.snapshot();
    let asset_id = snapshot.selected_asset_id.clone();
    let file = project
        .path()
        .join(&snapshot.assets.iter().find(|asset| asset.id == asset_id).unwrap().path);
    let clip = TweenClip::to(
        TweenTarget::<acacia_core::Vector3>::named("position").unwrap(),
        to.to_script(),
        duration,
        settings,
    )
    .unwrap();
    assert!(session.tween_insert_clip(&asset_id, 0, 0.0, &clip).is_success());
    let key = session
        .snapshot()
        .inspector_fields
        .iter()
        .find(|field| field.name == "Preview position: Node")
        .unwrap()
        .field_key
        .clone();
    let result = session.set_asset_field(&asset_id, &key, &node);
    assert!(result.is_success(), "{}", result.message);
    Fixture {
        session,
        file,
        asset_id,
        node,
        _project: project,
    }
}

/// The motion view the session publishes for its open tween.
pub(crate) fn motion(session: &EditorSession) -> TweenMotionView {
    session
        .snapshot()
        .extensions
        .get::<TweenMotionView>()
        .expect("an open tween publishes its motion view")
        .clone()
}
