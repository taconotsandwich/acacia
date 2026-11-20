use super::*;

#[cfg(feature = "editor-package-acacia-ui")]
#[test]
fn asset_journal_matches_transaction_id_not_duplicate_label() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorSession::create_project(&project_dir, None).unwrap();
    enable_test_engine_package(&project_dir, "acacia-ui");
    service.reload_package_refresh_state().unwrap();
    let css_file = project_dir.join("assets/ui/theme.css");
    std::fs::create_dir_all(css_file.parent().unwrap()).unwrap();
    std::fs::write(&css_file, ".panel { color: white; }\n").unwrap();
    service.refresh_assets();
    let import_service = service.project_import_service().unwrap();
    let asset_id = service
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/ui/theme.css")
        .unwrap()
        .id
        .clone();

    let first = project::edit_css_stylesheet_field_journaled(
        &import_service,
        &mut service.workspace.state,
        &asset_id,
        "decl:0:0",
        "#aaa",
    )
    .unwrap();
    let second = project::edit_css_stylesheet_field_journaled(
        &import_service,
        &mut service.workspace.state,
        &asset_id,
        "decl:0:0",
        "#bbb",
    )
    .unwrap();
    assert_eq!(first.label, second.label);
    assert_ne!(first.transaction_id, second.transaction_id);
    assert_eq!(
        service.workspace.state.next_undo_transaction_ids(),
        vec![second.transaction_id]
    );

    // Simulate a missing latest filesystem entry. Label matching would replay
    // `first` here because the labels are identical; id matching must refuse it.
    let mut history = super::super::workspace::OperationHistory::default();
    history.record_asset(first);
    assert!(
        history
            .undo_if_matches(Some(second.transaction_id), Some(&import_service))
            .unwrap()
            .is_empty()
    );
    assert!(std::fs::read_to_string(&css_file).unwrap().contains("#bbb"));
}

#[cfg(feature = "editor-package-acacia-ui")]
#[test]
fn asset_undo_returns_replay_metadata_for_document_reload() {
    let temp = tempfile::tempdir().unwrap();
    // An open resolves the project to its canonical directory, which on macOS
    // is not the symlinked temp path the test hands in, and the replay reports
    // paths under the resolved one.
    let project_dir = temp.path().canonicalize().unwrap().join("sample-project");
    let (mut service, _) = EditorSession::create_project(&project_dir, None).unwrap();
    enable_test_engine_package(&project_dir, "acacia-ui");
    service.reload_package_refresh_state().unwrap();
    let css_file = project_dir.join("assets/ui/theme.css");
    std::fs::create_dir_all(css_file.parent().unwrap()).unwrap();
    std::fs::write(&css_file, ".panel { color: white; }\n").unwrap();
    service.refresh_assets();
    let asset_id = service
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/ui/theme.css")
        .unwrap()
        .id
        .clone();

    let edited = service.set_css_stylesheet_field(&asset_id, "decl:0:0", "#aaa");
    assert_eq!(edited.status, EditorCommandStatus::Succeeded);

    let undone = service.undo();
    let replay = undone.history_replay.unwrap();
    assert_eq!(
        replay.label,
        format!("Edit CSS stylesheet {asset_id}.decl:0:0")
    );
    assert_eq!(replay.affected_asset_ids, vec![asset_id.parse().unwrap()]);
    assert!(replay.affected_paths.contains(&css_file));
    assert!(
        std::fs::read_to_string(&css_file)
            .unwrap()
            .contains("white")
    );

    let redone = service.redo();
    let redo_replay = redone.history_replay.unwrap();
    assert_eq!(redo_replay.transaction_id, replay.transaction_id);
    assert_eq!(redo_replay.affected_asset_ids, replay.affected_asset_ids);
    assert_eq!(redo_replay.affected_paths, replay.affected_paths);
    assert!(std::fs::read_to_string(&css_file).unwrap().contains("#aaa"));
}

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn session_undo_redo_timeline_track_and_clip_edits() {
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

    let added_track = session.timeline_add_track(&asset_id, "Hero", "TransformPosition");
    assert_eq!(added_track.status, EditorCommandStatus::Succeeded);
    assert!(
        added_track
            .refresh_hints
            .contains(&EditorRefreshHint::History)
    );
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
fn session_noop_asset_move_does_not_block_previous_undo() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/player.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "player").unwrap();
    session.register_asset("assets/custom/player.txt");
    let asset_id = session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/custom/player.txt")
        .unwrap()
        .id
        .clone();

    let renamed = session.rename_asset(&asset_id, "hero.txt");
    assert_eq!(renamed.status, EditorCommandStatus::Succeeded);
    let moved = session.move_asset(&asset_id, "assets/custom/hero.txt");
    assert_eq!(moved.status, EditorCommandStatus::NoOp);

    let undone = session.undo();
    assert_eq!(undone.status, EditorCommandStatus::Succeeded);
    assert!(project_dir.join("assets/custom/player.txt").exists());
    assert!(!project_dir.join("assets/custom/hero.txt").exists());
    assert!(
        session
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/player.txt")
    );
}

#[test]
fn session_undo_redo_restores_deleted_asset_files() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/delete-me.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "delete-me").unwrap();
    session.register_asset("assets/custom/delete-me.txt");
    let asset_id = session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/custom/delete-me.txt")
        .unwrap()
        .id
        .clone();

    let deleted = session.delete_asset(&asset_id);
    assert_eq!(deleted.status, EditorCommandStatus::Succeeded);
    assert!(!asset_path.exists());
    assert!(
        !session
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/delete-me.txt")
    );

    let undone = session.undo();
    assert_eq!(undone.status, EditorCommandStatus::Succeeded);
    assert_eq!(std::fs::read_to_string(&asset_path).unwrap(), "delete-me");
    assert!(
        session
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/delete-me.txt")
    );

    let redone = session.redo();
    assert_eq!(redone.status, EditorCommandStatus::Succeeded);
    assert!(!asset_path.exists());
}

#[test]
fn session_asset_undo_conflicts_leave_state_unchanged() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/conflict.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "original").unwrap();
    session.register_asset("assets/custom/conflict.txt");
    let asset_id = session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/custom/conflict.txt")
        .unwrap()
        .id
        .clone();

    session.delete_asset(&asset_id);
    std::fs::write(&asset_path, "conflict").unwrap();
    let undone = session.undo();

    assert_eq!(undone.status, EditorCommandStatus::Failed);
    assert_eq!(std::fs::read_to_string(&asset_path).unwrap(), "conflict");
    assert!(
        !session
            .snapshot()
            .assets
            .iter()
            .any(|asset| asset.path == "assets/custom/conflict.txt")
    );
}

#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn session_asset_undo_and_redo_leave_an_externally_edited_source_alone() {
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
    let added = session.timeline_add_track(&asset_id, "Hero", "TransformPosition");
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

/// The rename's file replay needs the import generation it left. A background
/// import replaces that source, so the rename can never replay again: it must
/// leave the history, not stay on top of it refusing every undo below. The
/// node created after it still undoes.
#[test]
fn a_background_import_drops_the_asset_steps_whose_source_changed() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let custom = project_dir.join("assets/custom");
    std::fs::create_dir_all(&custom).unwrap();
    std::fs::write(custom.join("player.txt"), "player").unwrap();
    assert!(
        session
            .import_asset("assets/custom/player.txt")
            .is_success()
    );
    let player = session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/custom/player.txt")
        .unwrap()
        .id
        .clone();
    assert!(session.rename_asset(&player, "hero.txt").is_success());
    let nodes = session.snapshot().nodes.len();
    assert!(session.create_node().is_success());

    std::fs::write(custom.join("hero.txt"), "changed outside").unwrap();
    let service = session.project_import_service().unwrap();
    let completion = service
        .import_files_with_progress(
            &[custom.join("hero.txt")],
            acacia_import::ImportOptions::default(),
            &acacia_import::ImportBatchCancellation::new(),
            |_| {},
        )
        .unwrap();
    let acacia_import::ImportBatchCompletion::Published {
        outcomes,
        generation_sha256,
    } = completion
    else {
        panic!("the background import publishes a generation");
    };
    assert!(
        session
            .apply_background_import(&outcomes, &generation_sha256)
            .is_success()
    );

    assert!(session.undo().is_success());
    assert_eq!(session.snapshot().nodes.len(), nodes);
    let stranded = session.undo();
    assert_eq!(stranded.status, EditorCommandStatus::NoOp, "{stranded:?}");
    assert_eq!(
        std::fs::read_to_string(custom.join("hero.txt")).unwrap(),
        "changed outside"
    );
}

fn assert_nothing_replayed(result: crate::session::EditorCommandResult, message: &str) {
    assert_eq!(result.status, EditorCommandStatus::NoOp, "{result:?}");
    assert_eq!(result.message, message);
    assert!(result.history_replay.is_none(), "{result:?}");
}

#[test]
fn undo_and_redo_with_nothing_to_replay_do_not_report_success() {
    let mut session = super::play::lamp_session();
    assert!(session.clear_undo_history().is_success());
    assert_nothing_replayed(session.undo(), "Nothing to undo.");
    assert_nothing_replayed(session.redo(), "Nothing to redo.");

    let id = session.snapshot().nodes[0].id.clone();
    assert!(session.rename_node(&id, "Renamed").is_success());
    let undone = session.undo();
    assert_eq!(undone.status, EditorCommandStatus::Succeeded);
    assert!(undone.history_replay.is_some());
    assert_nothing_replayed(session.undo(), "Nothing to undo.");
    let redone = session.redo();
    assert_eq!(redone.status, EditorCommandStatus::Succeeded);
    assert!(redone.history_replay.is_some());
    assert_nothing_replayed(session.redo(), "Nothing to redo.");

    // Nothing went wrong, so the menu and script routes see no error.
    let request = acacia_editor_protocol::EditorHostRequest::new(
        acacia_editor_protocol::routes::api::UNDO_EDITOR_UNDO_REDO,
    );
    let response = crate::host::EditorHost::new().dispatch(&mut session, request);
    assert!(response.is_success(), "{response:?}");
    assert_eq!(response.message, "Nothing to redo.");
}

#[test]
fn a_delayed_background_completion_preserves_a_newer_asset_edit() {
    delayed_background_completion(false);
}

#[test]
fn a_delayed_background_completion_preserves_asset_redo() {
    delayed_background_completion(true);
}

fn delayed_background_completion(undo_before_completion: bool) {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    const PATH: &str = "assets/custom/player.txt";
    let source = project_dir.join(PATH);
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(&source, "player").unwrap();
    assert!(session.import_asset(PATH).is_success());
    let (edited, _) = session.write_asset_bytes(PATH, b"hero", "First edit");
    assert!(edited.is_success(), "{edited:?}");

    let service = session.project_import_service().unwrap();
    let expected = acacia_asset::ProjectImportStore::open(&project_dir)
        .unwrap()
        .generation_sha256()
        .cloned()
        .unwrap();
    let acacia_import::ImportBatchCompletion::Published {
        outcomes,
        generation_sha256,
    } = service
        .import_files_with_progress(
            std::slice::from_ref(&source),
            acacia_import::ImportOptions::default(),
            &acacia_import::ImportBatchCancellation::new(),
            |_| {},
        )
        .unwrap()
    else {
        panic!("the background import publishes a generation");
    };
    assert_eq!(
        generation_sha256, expected,
        "an unchanged source import is a no-op"
    );

    // The worker has finished, but its completion waits in the UI queue while
    // another command changes HEAD and the corresponding asset history.
    if undo_before_completion {
        let undone = session.undo();
        assert!(undone.is_success(), "{undone:?}");
    } else {
        let (edited, _) = session.write_asset_bytes(PATH, b"champion", "Second edit");
        assert!(edited.is_success(), "{edited:?}");
    }
    let assets = session.snapshot().assets;
    assert!(
        session
            .apply_background_import(&outcomes, &generation_sha256)
            .is_success()
    );
    assert_eq!(session.snapshot().assets, assets);

    if undo_before_completion {
        let redone = session.redo();
        assert!(redone.is_success(), "{redone:?}");
        assert_eq!(std::fs::read_to_string(&source).unwrap(), "hero");
        let undone = session.undo();
        assert!(undone.is_success(), "{undone:?}");
        assert_eq!(std::fs::read_to_string(&source).unwrap(), "player");
    } else {
        for expected in ["hero", "player"] {
            let undone = session.undo();
            assert!(undone.is_success(), "{undone:?}");
            assert_eq!(std::fs::read_to_string(&source).unwrap(), expected);
        }
        for expected in ["hero", "champion"] {
            let redone = session.redo();
            assert!(redone.is_success(), "{redone:?}");
            assert_eq!(std::fs::read_to_string(&source).unwrap(), expected);
        }
    }
}

#[test]
fn unrelated_import_preserves_curve_undo_and_redo() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let folder = project_dir.join("assets/editor");
    std::fs::create_dir_all(&folder).unwrap();
    let curve = folder.join("curve.txt");
    std::fs::write(&curve, "Linear\n0 0\n1 1\n").unwrap();
    assert!(session.import_asset("assets/editor/curve.txt").is_success());
    for (bytes, label) in [
        ("Step\n0 0\n1 1\n", "Step curve"),
        ("Linear\n0 0\n1 2\n", "Move point"),
    ] {
        let (result, _) =
            session.write_asset_bytes("assets/editor/curve.txt", bytes.as_bytes(), label);
        assert!(result.is_success(), "{result:?}");
    }
    assert!(session.undo().is_success());
    let unrelated = folder.join("unrelated.txt");

    let service = session.project_import_service().unwrap();
    for contents in ["a different asset", "updated independently"] {
        std::fs::write(&unrelated, contents).unwrap();
        let acacia_import::ImportBatchCompletion::Published {
            outcomes,
            generation_sha256,
        } = service
            .import_files_with_progress(
                std::slice::from_ref(&unrelated),
                acacia_import::ImportOptions::default(),
                &acacia_import::ImportBatchCancellation::new(),
                |_| {},
            )
            .unwrap()
        else {
            panic!("the unrelated asset is published");
        };
        assert!(
            session
                .apply_background_import(&outcomes, &generation_sha256)
                .is_success()
        );
        let store = acacia_asset::ProjectImportStore::open(&project_dir).unwrap();
        assert_eq!(store.generation_sha256(), Some(&generation_sha256));
        let key = acacia_asset::AssetKey::project("assets/editor/unrelated.txt").unwrap();
        let imported = store
            .manifest(service.target())
            .unwrap()
            .get(&key)
            .unwrap()
            .clone();
        assert_eq!(session.snapshot().undo_label, "Step curve");
        assert_eq!(session.snapshot().redo_label, "Move point");
        for (undo, expected) in [
            (true, "Linear\n0 0\n1 1\n"),
            (false, "Step\n0 0\n1 1\n"),
            (false, "Linear\n0 0\n1 2\n"),
        ] {
            let result = if undo { session.undo() } else { session.redo() };
            assert_eq!(result.status, EditorCommandStatus::Succeeded, "{result:?}");
            assert_eq!(std::fs::read_to_string(&curve).unwrap(), expected);
            assert_eq!(std::fs::read_to_string(&unrelated).unwrap(), contents);
            let replayed = acacia_asset::ProjectImportStore::open(&project_dir).unwrap();
            assert!(
                replayed
                    .registry()
                    .lookup_by_path("assets/editor/unrelated.txt")
                    .is_some()
            );
            assert_eq!(
                replayed.manifest(service.target()).unwrap().get(&key),
                Some(&imported)
            );
            assert!(
                session
                    .snapshot()
                    .assets
                    .iter()
                    .any(|asset| asset.path == "assets/editor/unrelated.txt")
            );
        }
        assert!(session.undo().is_success());
    }
}
