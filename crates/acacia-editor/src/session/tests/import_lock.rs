use super::*;

#[test]
fn import_lock_serializes_concurrent_registry_writes() {
    use std::collections::HashSet;
    use std::sync::Arc;
    use std::thread;

    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();

    // The accessor hands out the one shared lock (the same allocation on every
    // call), and it is the same lock the session's manual-import path takes
    // internally (`import_asset_with_options`). The background auto-import worker
    // is handed a clone of this exact `Arc`.
    let lock = session.import_lock();
    assert!(
        Arc::ptr_eq(&lock, &session.import_lock()),
        "import_lock() must return the one shared lock, not a fresh one"
    );

    let custom = project_dir.join("assets/custom");
    std::fs::create_dir_all(&custom).unwrap();
    let worker_names: Vec<String> = (0..8).map(|i| format!("asset_{i}.txt")).collect();
    for name in &worker_names {
        std::fs::write(custom.join(name), format!("payload-{name}")).unwrap();
    }
    std::fs::write(custom.join("main.txt"), "payload-main").unwrap();

    // Import every worker file concurrently through the worker's exact critical
    // section (headless import bracketed by the shared lock), while the main
    // thread simultaneously imports its own file through the session (which takes
    // the same lock internally). Each import is a read-modify-write of the single
    // `assets.registry`; without the shared lock these would clobber one another
    // (last-writer-wins) and lose entries. Serialized, every write must land.
    //
    // Note (honest): a single passing run demonstrates the locked path preserves
    // all writes; it cannot by itself prove the unlocked path would fail (that is
    // inherently racy). The guarantee rests on the shared-lock structure asserted
    // above plus this end-to-end completeness check.
    let mut handles = Vec::new();
    for name in &worker_names {
        let project_dir = project_dir.clone();
        let lock = Arc::clone(&lock);
        let rel = format!("assets/custom/{name}");
        handles.push(thread::spawn(move || {
            let source_file = project_dir.join(&rel);
            let _guard = lock.lock().unwrap_or_else(|poison| poison.into_inner());
            crate::project::import_project_file_headless(
                &project_dir,
                &source_file,
                crate::project::ProjectImportOptions::new(true),
            )
            .unwrap();
        }));
    }
    // Contends on the same lock as the workers, exercising session <-> worker
    // serialization rather than only worker <-> worker.
    let main_import = session.import_asset("assets/custom/main.txt");
    assert_eq!(main_import.status, EditorCommandStatus::Succeeded);
    for handle in handles {
        handle.join().unwrap();
    }

    // Reopen from disk: every concurrently-imported asset survived in the
    // registry as an imported entry.
    let (reopened, _) = EditorSession::open_project(&project_dir).unwrap();
    let imported: HashSet<String> = reopened
        .snapshot()
        .assets
        .into_iter()
        .filter(|asset| asset.lifecycle_state == crate::state::AssetLifecycleState::Imported)
        .map(|asset| asset.path)
        .collect();
    for name in worker_names
        .iter()
        .chain(std::iter::once(&"main.txt".to_string()))
    {
        let rel = format!("assets/custom/{name}");
        assert!(
            imported.contains(&rel),
            "{rel} should be imported and present in the registry after concurrent writes"
        );
    }
}
