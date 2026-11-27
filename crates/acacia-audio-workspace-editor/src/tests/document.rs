//! The document host's rules that hold without an editor. The editor test
//! `audio_documents` drives them through windows and the real routes.

use std::collections::HashSet;

use acacia_audio_session_editor::catalog::{EVENT_DATA_TYPE, SNAPSHOT_DATA_TYPE};
use acacia_audio_session_editor::document::{
    AUDIO_PANELS, CHROME_ACTIONS, DOCUMENT_CHECKS, panels_for,
};

/// A panel document's source, from its `package://acacia-audio/` path.
fn panel_document(package_path: &str) -> String {
    let relative = package_path
        .strip_prefix("package://acacia-audio/")
        .expect("a panel document lives in this package");
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap();
    let package = acacia_engine_packages::package_spec("acacia-audio").unwrap();
    let files = package
        .editor_crates
        .iter()
        .map(|owner| crates.join(owner).join("editor-assets").join(relative))
        .filter(|file| file.is_file())
        .collect::<Vec<_>>();
    assert_eq!(
        files.len(),
        1,
        "{package_path} must have one asset owner: {files:?}"
    );
    std::fs::read_to_string(&files[0]).unwrap()
}

#[test]
fn panels_are_unique_and_every_document_carries_the_chrome_and_its_elements() {
    let mut ids = HashSet::new();
    assert!(!AUDIO_PANELS.is_empty());
    for panel in AUDIO_PANELS.iter() {
        assert!(
            ids.insert(panel.id),
            "panel '{}' is registered twice",
            panel.id
        );
        let document = panel_document(panel.document);
        let carries = |id: &str| document.contains(&format!("id=\"{id}\""));
        for id in CHROME_ACTIONS {
            assert!(
                carries(id),
                "{} lacks chrome element '{id}'",
                panel.document
            );
        }
        assert!(
            carries(panel.landmark),
            "{} lacks its landmark",
            panel.document
        );
        for id in panel.actions {
            assert!(carries(id), "{} lacks element '{id}'", panel.document);
        }
    }
}

#[test]
fn every_document_type_opens_with_its_own_panel_and_falls_back_on_source() {
    for data_type in [
        EVENT_DATA_TYPE,
        SNAPSHOT_DATA_TYPE,
        "acacia.audio.audioconversionprofile",
        "acacia.audio.audiostategroup",
        "acacia.audio.audiosurfacematerial",
        "acacia.audio.audioreflectsettings",
    ] {
        let panels = panels_for(data_type);
        assert!(panels.len() >= 2, "{data_type} has {} panels", panels.len());
        assert_eq!(panels.last().unwrap().title, "Source");
        assert_ne!(panels[0].title, "Source");
        assert!(
            DOCUMENT_CHECKS
                .iter()
                .any(|check| check.data_type == data_type)
        );
    }
    assert!(panels_for("Graph").is_empty());
}
