use super::*;

fn operation(file: &std::path::Path, before: Option<Vec<u8>>) -> AssetFilesystemOperation {
    AssetFilesystemOperation {
        transaction_id: EditorTransactionId::new(),
        label: "Synthetic asset edit".into(),
        project_dir: file.parent().unwrap().to_path_buf(),
        before_generation_sha256: acacia_asset::hash_bytes(b"before"),
        after_generation_sha256: acacia_asset::hash_bytes(b"after"),
        moves: vec![],
        rewrites: vec![AssetFileRewrite {
            file: file.to_path_buf(),
            reimport_file: file.to_path_buf(),
            asset_id: AssetId::new(),
            before_bytes: before,
            after_bytes: b"authored".to_vec(),
        }],
    }
}

#[test]
fn creation_and_an_existing_empty_file_have_different_replay_preconditions() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("asset.acaciadata");
    let creation = operation(&file, None);
    assert!(creation.require_rewrite_sources(false).is_ok());
    std::fs::write(&file, []).unwrap();
    assert!(matches!(
        creation.require_rewrite_sources(false),
        Err(EditorProjectError::ExternalAssetChange(_))
    ));
    let edit = operation(&file, Some(vec![]));
    assert!(edit.require_rewrite_sources(false).is_ok());
    assert_eq!(std::fs::read(&file).unwrap(), b"");
}

#[test]
fn undo_rejects_changed_or_deleted_source_without_overwriting_external_work() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("asset.acaciadata");
    let edit = operation(&file, Some(b"before".to_vec()));
    std::fs::write(&file, b"external").unwrap();
    assert!(edit.require_rewrite_sources(true).is_err());
    assert_eq!(std::fs::read(&file).unwrap(), b"external");
    std::fs::write(&file, b"authored").unwrap();
    assert!(edit.require_rewrite_sources(true).is_ok());
    std::fs::remove_file(&file).unwrap();
    assert!(edit.require_rewrite_sources(true).is_err());
    assert!(!file.exists());
}

#[test]
fn renamed_sources_validate_the_pre_move_path_for_redo_and_post_move_path_for_undo() {
    let dir = tempfile::tempdir().unwrap();
    let from = dir.path().join("old.cs");
    let to = dir.path().join("new.cs");
    let mut edit = operation(&to, Some(b"before".to_vec()));
    edit.moves.push(AssetFileMove {
        from: from.clone(),
        to: to.clone(),
    });
    std::fs::write(&from, b"before").unwrap();
    assert!(edit.require_rewrite_sources(false).is_ok());
    assert!(!to.exists());
    std::fs::rename(from, &to).unwrap();
    std::fs::write(&to, b"authored").unwrap();
    assert!(edit.require_rewrite_sources(true).is_ok());
}

#[test]
fn undoing_an_edit_that_created_a_file_removes_it_and_redo_restores_it() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = crate::state::EditorState::default();
    let (_, service) = crate::project::create_project_into_state(&mut state, &project_dir, None).unwrap();
    let (created, asset_id) = crate::project::write_project_asset_bytes_journaled(
        &service,
        &mut state,
        "assets/created.txt",
        b"authored",
        "Create",
    )
    .unwrap();
    let file = created.moves[0].to.clone();
    let mut edit = operation(&file, None);
    edit.project_dir = created.project_dir;
    edit.before_generation_sha256 = created.before_generation_sha256;
    edit.after_generation_sha256 = created.after_generation_sha256;
    edit.rewrites[0].asset_id = asset_id;

    edit.undo(&service).unwrap();
    assert!(!file.exists());

    edit.redo(&service).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), b"authored");
}

#[test]
fn a_replay_that_fails_part_way_puts_back_every_file_it_moved_or_wrote() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let mut state = crate::state::EditorState::default();
    let (_, service) = crate::project::create_project_into_state(&mut state, &project_dir, None).unwrap();
    let (created, _) = crate::project::write_project_asset_bytes_journaled(
        &service,
        &mut state,
        "assets/created.txt",
        b"authored",
        "Create",
    )
    .unwrap();
    let file = created.moves[0].to.clone();
    let trashed = created.moves[0].from.clone();
    created.undo(&service).unwrap();
    assert!(trashed.exists() && !file.exists());

    // The second write needs the file the first one wrote as a folder, so
    // the redo fails after it moved one file and wrote another.
    let blocker = project_dir.join("assets/blocker");
    let mut failing = created.clone();
    for (path, bytes) in [(blocker.clone(), b"first"), (blocker.join("inner.txt"), b"other")] {
        failing.rewrites.push(AssetFileRewrite {
            file: path.clone(),
            reimport_file: path,
            asset_id: AssetId::new(),
            before_bytes: None,
            after_bytes: bytes.to_vec(),
        });
    }

    assert!(failing.redo(&service).is_err());
    assert!(
        trashed.exists() && !file.exists(),
        "the failed redo left the created file moved"
    );
    assert!(!blocker.exists(), "the failed redo left a file it wrote");

    created.redo(&service).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), b"authored");
}

/// A file that cannot be put back stays as the failed edit left it, and the
/// error says where that is; the other files still go back.
#[test]
fn a_failed_edit_names_the_file_it_could_not_put_back() {
    let dir = tempfile::tempdir().unwrap();
    let moved = |name: &str| AssetFileMove {
        from: dir.path().join(name),
        to: dir.path().join("trash").join(name),
    };
    let (lost, kept) = (moved("lost.txt"), moved("kept.txt"));
    let written = dir.path().join("written.txt");
    std::fs::create_dir(dir.path().join("trash")).unwrap();
    std::fs::write(&kept.to, "kept").unwrap();
    std::fs::write(&written, "edited").unwrap();

    let error = take_back_files(
        EditorProjectError::AssetPathExists("assets/taken.txt".into()),
        &[(written.clone(), Some(b"before"))],
        &[lost.clone(), kept.clone()],
    )
    .to_string();

    assert!(error.contains("asset path already exists: assets/taken.txt"), "{error}");
    let stranded = format!("{} is still at {}", lost.from.display(), lost.to.display());
    assert!(error.contains(&stranded), "{error}");
    assert!(!error.contains("kept.txt"), "{error}");
    assert_eq!(std::fs::read(&kept.from).unwrap(), b"kept");
    assert_eq!(std::fs::read(&written).unwrap(), b"before");
}

#[test]
fn pure_rewrite_coalescing_guards_barriers_mismatches_and_roundtrips() {
    let dir = tempfile::tempdir().unwrap();
    let file_a = dir.path().join("a.txt");
    let file_b = dir.path().join("b.txt");
    let gen0 = acacia_asset::hash_bytes(b"g0");
    let gen1 = acacia_asset::hash_bytes(b"g1");
    let gen2 = acacia_asset::hash_bytes(b"g2");

    // Creation (before_bytes == None) is a barrier, never a pure rewrite.
    let create = operation(&file_a, None);
    assert!(!create.is_pure_rewrite());

    // Metadata-only op (no rewrites) is a barrier.
    let metadata_only = AssetFilesystemOperation::unchanged("Labels".into(), dir.path().to_path_buf(), gen0.clone());
    assert!(!metadata_only.is_pure_rewrite());

    // Move op is a barrier.
    let mut moved = operation(&file_a, Some(b"v0".to_vec()));
    moved.moves.push(AssetFileMove {
        from: file_a.clone(),
        to: file_b.clone(),
    });
    assert!(!moved.is_pure_rewrite());

    // Chained pure rewrites coalesce, keeping first before and latest after.
    let mut first = operation(&file_a, Some(b"v0".to_vec()));
    first.before_generation_sha256 = gen0.clone();
    first.after_generation_sha256 = gen1.clone();
    first.rewrites[0].after_bytes = b"v1".to_vec();
    assert!(first.is_pure_rewrite());

    // Generation gap refuses coalescing.
    let mut wrong_gen = operation(&file_a, Some(b"v1".to_vec()));
    wrong_gen.before_generation_sha256 = gen2.clone();
    wrong_gen.after_generation_sha256 = gen2.clone();
    assert!(!first.can_coalesce_rewrite(&wrong_gen));

    // Mid-scope external edit mismatch (before_bytes != previous after_bytes) refuses coalescing.
    let mut external_mismatch = operation(&file_a, Some(b"external".to_vec()));
    external_mismatch.before_generation_sha256 = gen1.clone();
    external_mismatch.after_generation_sha256 = gen2.clone();
    assert!(!first.can_coalesce_rewrite(&external_mismatch));

    // Roundtrip back to v0 drops the file and leaves has_effect() false when generation matches.
    let mut back = operation(&file_a, Some(b"v1".to_vec()));
    back.before_generation_sha256 = gen1.clone();
    back.after_generation_sha256 = gen0.clone();
    back.rewrites[0].after_bytes = b"v0".to_vec();
    assert!(first.can_coalesce_rewrite(&back));
    first.coalesce_rewrite(back);
    assert!(first.rewrites.is_empty());
    assert!(!first.has_effect());
}
