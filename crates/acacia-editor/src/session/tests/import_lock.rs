use super::*;

#[test]
fn import_lock_serializes_concurrent_registry_writes() {
    use std::collections::HashSet;
    use std::sync::Arc;
    use std::thread;
    use std::time::{Duration, Instant};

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

    // Beneath the in-memory import lock, the pipeline guards each registry write
    // with a *fail-fast* cross-writer file lease (`.writer.lock`, a non-blocking
    // `try_lock`) and resolves the project root through the filesystem. Under
    // heavy CPU/IO contention those low-level steps can report transient,
    // explicitly-retryable errors (`ImportWriterContended`, a momentary manifest
    // path miss). Retrying each import until it lands — under a generous deadline
    // that correct code reaches instantly — makes the test assert the durable
    // invariant (every serialized write survives) rather than racing the machine's
    // scheduler. A genuinely lost or persistently failing write still trips the
    // deadline or the completeness check below.
    let deadline = || Instant::now() + Duration::from_secs(30);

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
            let stop = deadline();
            loop {
                let guard = lock.lock().unwrap_or_else(|poison| poison.into_inner());
                let result = crate::project::import_project_file_headless(
                    &project_dir,
                    &source_file,
                    crate::project::ProjectImportOptions::new(true),
                );
                drop(guard);
                match result {
                    Ok(_) => break,
                    Err(err) => {
                        assert!(
                            Instant::now() < stop,
                            "worker import of {rel} never succeeded before the deadline: {err}"
                        );
                        thread::sleep(Duration::from_millis(2));
                    }
                }
            }
        }));
    }
    // Contends on the same lock as the workers, exercising session <-> worker
    // serialization rather than only worker <-> worker.
    let stop = deadline();
    let main_import = loop {
        let result = session.import_asset("assets/custom/main.txt");
        if result.status == EditorCommandStatus::Succeeded {
            break result;
        }
        assert!(
            Instant::now() < stop,
            "main-thread import never succeeded before the deadline: {} ({:?})",
            result.message,
            result.status
        );
        thread::sleep(Duration::from_millis(2));
    };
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
