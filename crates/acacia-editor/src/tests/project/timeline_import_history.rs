#[cfg(feature = "editor-package-acacia-timeline")]
#[test]
fn timeline_edits_publish_before_journaling_and_survive_watcher_reimports() {
    for duration_edit in [false, true] {
        let (_temp, mut state, service, asset_id, source) = project_with_empty_timeline();
        let before = std::fs::read(&source).unwrap();
        let operation = if duration_edit {
            set_project_asset_field_journaled(&service, &mut state, &asset_id, "duration", "12.25")
                .unwrap()
        } else {
            timeline_add_track(&service, &mut state, &asset_id, "Move", "TransformPosition")
                .unwrap()
                .0
        };
        let after = std::fs::read(&source).unwrap();
        assert_ne!(before, after);

        let reimport = || {
            service
                .import_files_with_progress(
                    std::slice::from_ref(&source),
                    acacia_import::ImportOptions::default(),
                    &acacia_import::ImportBatchCancellation::new(),
                    |_| {},
                )
                .unwrap();
        };
        // The filesystem watcher sees the same write after the command returns.
        reimport();
        operation.undo(&service).expect("undo after watcher import");
        assert_eq!(std::fs::read(&source).unwrap(), before);
        reimport();
        operation.redo(&service).expect("redo after watcher import");
        assert_eq!(std::fs::read(&source).unwrap(), after);
        reimport();
        operation
            .undo(&service)
            .expect("repeat undo after reimport");
        assert_eq!(std::fs::read(&source).unwrap(), before);
    }
}
