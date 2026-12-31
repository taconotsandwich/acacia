use super::*;

#[test]
fn session_undo_redo_timeline_track_and_clip_edits() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let (created, path) = session.create_timeline("Shot", 8.0);
    assert_eq!(created.status, EditorCommandStatus::Succeeded);
    let path = path.unwrap();
    let asset_id = session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .unwrap()
        .id
        .clone();
    let source = project_dir.join(&path);

    // Count tracks and clips straight from the source file, so the assertions
    // exercise the journaled filesystem undo without depending on the asset
    // selection (re-selecting would push its own undo command).
    let counts = |src: &std::path::Path| -> (usize, usize) {
        let text = std::fs::read_to_string(src).unwrap();
        let table = toml::from_str::<acacia_binary::Table>(&text).unwrap();
        let tracks = table.get("tracks").and_then(acacia_binary::Value::as_array);
        let track_count = tracks.map_or(0, Vec::len);
        let clip_count = tracks.map_or(0, |tracks| {
            tracks
                .iter()
                .filter_map(acacia_binary::Value::as_table)
                .map(|track| {
                    track
                        .get("clips")
                        .and_then(acacia_binary::Value::as_array)
                        .map_or(0, Vec::len)
                })
                .sum()
        });
        (track_count, clip_count)
    };

    let added_track = session.timeline_add_track(&asset_id, "Hero", "Transform3DPosition");
    assert_eq!(added_track.status, EditorCommandStatus::Succeeded);
    assert!(added_track.refresh_hints.contains(&EditorRefreshHint::History));
    assert_eq!(counts(&source), (1, 0));
    let track_id = {
        let text = std::fs::read_to_string(&source).unwrap();
        let table = toml::from_str::<acacia_binary::Table>(&text).unwrap();
        table["tracks"].as_array().unwrap()[0].as_table().unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string()
    };

    let added_clip = session.timeline_add_clip(&asset_id, &track_id, 1.0, 2.0);
    assert_eq!(added_clip.status, EditorCommandStatus::Succeeded);
    assert_eq!(counts(&source), (1, 1));

    // Undo unwinds the clip, then the track, through the asset journal in
    // lockstep with the engine command history.
    assert_eq!(session.undo().status, EditorCommandStatus::Succeeded);
    assert_eq!(counts(&source), (1, 0));
    assert_eq!(session.undo().status, EditorCommandStatus::Succeeded);
    assert_eq!(counts(&source), (0, 0));

    // Redo re-applies the track, then the clip.
    assert_eq!(session.redo().status, EditorCommandStatus::Succeeded);
    assert_eq!(counts(&source), (1, 0));
    assert_eq!(session.redo().status, EditorCommandStatus::Succeeded);
    assert_eq!(counts(&source), (1, 1));
}

#[test]
fn session_asset_undo_and_redo_leave_an_externally_edited_source_alone() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let (_, path) = session.create_timeline("Shot", 8.0);
    let path = path.unwrap();
    let asset_id = session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == path)
        .unwrap()
        .id
        .clone();
    let source = project_dir.join(&path);
    let before = std::fs::read(&source).unwrap();
    let added = session.timeline_add_track(&asset_id, "Hero", "Transform3DPosition");
    assert_eq!(added.status, EditorCommandStatus::Succeeded);
    let after = std::fs::read(&source).unwrap();

    std::fs::write(&source, "# edited outside the editor\n").unwrap();
    let undone = session.undo();
    assert_eq!(undone.status, EditorCommandStatus::Failed);
    assert!(
        undone.message.contains("changed outside the editor"),
        "{}",
        undone.message
    );
    assert_eq!(
        std::fs::read_to_string(&source).unwrap(),
        "# edited outside the editor\n"
    );

    std::fs::write(&source, &after).unwrap();
    assert_eq!(session.undo().status, EditorCommandStatus::Succeeded);
    assert_eq!(std::fs::read(&source).unwrap(), before);

    std::fs::write(&source, "# edited outside the editor\n").unwrap();
    assert_eq!(session.redo().status, EditorCommandStatus::Failed);
    assert_eq!(
        std::fs::read_to_string(&source).unwrap(),
        "# edited outside the editor\n"
    );
}

#[test]
fn creating_a_timeline_is_one_undo_step() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let (mut session, _) = EditorSession::create_project(temp.path().join("sample-project"), None).unwrap();
    acacia_editor::session::fixture::assert_creation_is_one_undo_step(&mut session, |session| {
        session.create_and_select_asset(acacia_editor::session::AssetCreation::Timeline)
    });
}
