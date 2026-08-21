use super::*;

#[test]
fn project_import_service_serializes_concurrent_imports() {
    use std::collections::HashSet;

    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let service = session.project_import_service().unwrap();

    let custom = project_dir.join("assets/custom");
    std::fs::create_dir_all(&custom).unwrap();
    let worker_names: Vec<String> = (0..4).map(|i| format!("asset_{i}.txt")).collect();
    for name in &worker_names {
        std::fs::write(custom.join(name), format!("payload-{name}")).unwrap();
    }
    std::fs::write(custom.join("main.txt"), "payload-main").unwrap();

    let mut handles = Vec::new();
    for name in &worker_names {
        let service = service.clone();
        let source_file = custom.join(name);
        handles.push(std::thread::spawn(move || {
            service
                .import_file_with_options(
                    &source_file,
                    acacia_import::ImportOptions { force: true },
                )
                .unwrap();
        }));
    }
    assert_eq!(
        session.import_asset("assets/custom/main.txt").status,
        EditorCommandStatus::Succeeded
    );
    for handle in handles {
        handle.join().unwrap();
    }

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
        assert!(imported.contains(&format!("assets/custom/{name}")));
    }
}
