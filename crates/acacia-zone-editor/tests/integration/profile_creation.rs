//! Making a `ZoneProfile`, new or as a clone of another, is one undo step
//! that takes its file away.

use acacia_editor::package::NewAssetProvider;
use acacia_editor::presentation::asset_structure::AssetStructurePanel;
use acacia_editor::presentation::inspector::InspectorPanel;
use acacia_editor::session::fixture::assert_creation_is_one_undo_step;
use acacia_editor::session::{EditorCommandResult, EditorSession};
use acacia_editor_protocol::EditorRegistry;

const CLONE_PROFILE_KEY: &str = "zone.clone_profile";

fn new_project(temp: &tempfile::TempDir) -> EditorSession {
    crate::initialize_editor_registry();
    EditorSession::create_project(temp.path().join("project"), None)
        .unwrap()
        .0
}

/// Make the profile `name` as the Asset Browser's `zone_profile` kind does,
/// answering the result and the new profile's path.
fn create_profile(session: &mut EditorSession, name: &str) -> (EditorCommandResult, Option<String>) {
    let mut registry = EditorRegistry::default();
    acacia_zone_editor::register(&mut registry);
    let create = registry
        .entries::<NewAssetProvider>()
        .iter()
        .find(|provider| provider.kind == "zone_profile")
        .unwrap()
        .create;
    create(session, name)
}

/// A new project holding the profile `Fog`, selected, and its asset.
fn project_with_fog(temp: &tempfile::TempDir) -> (EditorSession, String) {
    let mut session = new_project(temp);
    let (created, path) = create_profile(&mut session, "Fog");
    assert!(created.is_success(), "{created:?}");
    let path = path.unwrap();
    let snapshot = session.snapshot();
    let fog = snapshot
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .unwrap()
        .id
        .clone();
    assert!(session.select_asset(&fog).is_success());
    (session, fog)
}

#[test]
fn creating_a_zone_profile_is_one_undo_step() {
    let temp = tempfile::tempdir().unwrap();
    let mut session = new_project(&temp);
    assert_creation_is_one_undo_step(&mut session, |session| create_profile(session, "Fog").0);
}

#[test]
fn cloning_a_zone_profile_under_a_new_name_is_one_undo_step() {
    let temp = tempfile::tempdir().unwrap();
    let (mut session, fog) = project_with_fog(&temp);
    assert_creation_is_one_undo_step(&mut session, |session| {
        session.set_asset_field(&fog, CLONE_PROFILE_KEY, "FogCopy")
    });
}

#[test]
fn cloning_a_zone_profile_from_its_inspector_row_is_one_undo_step() {
    let temp = tempfile::tempdir().unwrap();
    let (mut session, _) = project_with_fog(&temp);
    let snapshot = session.snapshot();
    let panel = InspectorPanel::from_snapshot(&snapshot, &AssetStructurePanel::from_snapshot(&snapshot));
    let row = panel
        .rows
        .iter()
        .find(|row| row.field_key == CLONE_PROFILE_KEY)
        .unwrap();
    let stamp = row.stamp.clone();
    assert_creation_is_one_undo_step(&mut session, |session| {
        session.act_on_inspector_row(&stamp, "clone-zone-profile")
    });
}
