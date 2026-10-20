use super::*;
use crate::import_watcher::test_support::fixture_project_import_service;
use std::collections::BTreeMap;

#[test]
fn direct_events_respect_editor_folder_claims_and_preserve_dependency_events() {
    for dependency_only in [false, true] {
        let project = tempfile::tempdir().unwrap();
        let root = project.path();
        std::fs::write(root.join("acacia.toml"), "[project]\nname = \"scoped-events\"\n[engine]\nversion = \"acacia-test-engine\"\n[engine.packages]\nenabled = []\n").unwrap();
        let sources = [
            "assets/ui/game.html",
            "assets/ui/game.css",
            "assets/editor/palette.html",
            "assets/editor/palette.css",
        ];
        for source in sources {
            let path = root.join(source);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "source").unwrap();
        }
        let service = fixture_project_import_service(root);
        let extensions = project::project_importable_extensions(&service).unwrap();
        let dependencies = if dependency_only {
            BTreeMap::from([(
                "assets/ui/game.html".to_string(),
                vec!["assets/editor/palette.html".to_string()],
            )])
        } else {
            BTreeMap::new()
        };
        let mut watcher = ImportWatcher::new(
            root.to_path_buf(),
            PackageManifest::read(root).unwrap(),
            extensions,
            dependencies,
            service.clone(),
        )
        .unwrap();
        let observed = if dependency_only {
            &sources[..1]
        } else {
            &sources[..]
        };
        watcher.absorb_paths(
            observed
                .iter()
                .map(|source| (source.to_string(), EventState::Present))
                .collect(),
        );
        let expected = if dependency_only {
            BTreeSet::from(["assets/editor/palette.html".to_string()])
        } else {
            BTreeSet::from([
                "assets/editor/palette.html".to_string(),
                "assets/editor/palette.css".to_string(),
            ])
        };
        assert_eq!(watcher.pending_imports.pending_paths(), expected);
        watcher.shutdown();
        service.shutdown().unwrap();
    }
}
