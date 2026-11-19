//! The document host's rules that hold without an editor. The editor test
//! `audio_documents` drives them through windows and the real routes.

use std::collections::HashSet;

use acacia_audio::{AudioEventDefinition, AudioStateEntry, AudioStateGroup, SnapshotData};

use crate::document::{
    AUDIO_PANELS, CHROME_ACTIONS, DOCUMENT_CHECKS, document_table, merge_document, panels_for,
};
use crate::event::{EVENT_DATA_TYPE, SNAPSHOT_DATA_TYPE, event_template, snapshot_template};

/// A panel document's source, from its `package://acacia-audio/` path.
fn panel_document(package_path: &str) -> String {
    let relative = package_path
        .strip_prefix("package://acacia-audio/")
        .expect("a panel document lives in this package");
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("editor-assets")
        .join(relative);
    std::fs::read_to_string(&file).unwrap_or_else(|error| panic!("{}: {error}", file.display()))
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

#[test]
fn templates_decode_validate_and_carry_their_type_header() {
    let event: AudioEventDefinition = toml::from_str(&event_template("step")).unwrap();
    event.validate().unwrap();
    assert_eq!(event.name, "step");
    assert_eq!(event.asset_references().count(), 0);

    let snapshot: SnapshotData = toml::from_str(&snapshot_template("duck")).unwrap();
    snapshot.validate().unwrap();
    assert_eq!(snapshot.name, "duck");

    assert!(event_template("step").starts_with(&format!("type = \"{EVENT_DATA_TYPE}\"")));
    assert!(snapshot_template("duck").starts_with(&format!("type = \"{SNAPSHOT_DATA_TYPE}\"")));
}

#[test]
fn merging_a_document_keeps_comments_and_what_the_type_does_not_model() {
    let source = "# The event the footsteps use.\ntype = \"acacia.audio.audioevent\"\nname = \"step\" # shown in the mixer\nbus = \"Master\"\npriority = 128\nmax_instances = 4\nstealing = \"oldest\"\nfuture_key = 7\n\n[instrument]\n# Decided at play.\ntype = \"programmer\"\nname = \"step\"\n";
    let before = document_table(&toml::from_str::<AudioEventDefinition>(source).unwrap()).unwrap();
    let mut changed = toml::from_str::<AudioEventDefinition>(source).unwrap();
    changed.bus = "SFX".to_string();
    let after = document_table(&changed).unwrap();

    let merged = merge_document(source, &before, &after).unwrap();

    assert!(merged.contains("# The event the footsteps use."));
    assert!(merged.contains("name = \"step\" # shown in the mixer"));
    assert!(merged.contains("# Decided at play."));
    assert!(merged.contains("future_key = 7"));
    assert!(merged.contains("bus = \"SFX\""));
    assert!(!merged.contains("bus = \"Master\""));
}

const STATE_GROUP: &str = r#"# The weather the mix follows.
type = "acacia.audio.audiostategroup"
name = "weather"
default_state = "sun"

[[states]]
# A clear sky.
name = "sun"

[[states]]
name = "rain"

[[transitions]]
# Into the storm, slowly.
from = "sun"
to = "rain"
fade = { seconds = 0.35, shape = "s_curve" } # matched to the thunder

[[transitions]]
from = "rain"
to = "sun"
fade = { seconds = 0.25, shape = "linear" }
"#;

/// `source` after `edit`, merged as a document stage merges it.
fn staged(source: &str, edit: impl FnOnce(&mut AudioStateGroup)) -> (String, AudioStateGroup) {
    let read: AudioStateGroup = toml::from_str(source).unwrap();
    let mut changed = read.clone();
    edit(&mut changed);
    let merged = merge_document(
        source,
        &document_table(&read).unwrap(),
        &document_table(&changed).unwrap(),
    )
    .unwrap();
    assert_eq!(toml::from_str::<AudioStateGroup>(&merged).unwrap(), changed);
    (merged, changed)
}

#[test]
fn an_edited_array_of_tables_keeps_its_sections_comments_and_f32_values() {
    let (merged, _) = staged(STATE_GROUP, |group| {
        group.transitions[1].fade.seconds = 0.35;
        group.states.push(AudioStateEntry {
            name: "snow".to_string(),
            snapshot: None,
        });
    });
    assert!(
        merged.starts_with("# The weather the mix follows.\n"),
        "{merged}"
    );
    assert!(
        merged.contains("# A clear sky.\nname = \"sun\""),
        "{merged}"
    );
    assert!(
        merged.contains("# Into the storm, slowly.\nfrom = \"sun\""),
        "{merged}"
    );
    assert!(
        merged.contains("shape = \"s_curve\" } # matched to the thunder"),
        "{merged}"
    );
    assert_eq!(merged.matches("[[states]]").count(), 3, "{merged}");
    assert_eq!(merged.matches("[[transitions]]").count(), 2, "{merged}");
    assert_eq!(merged.matches("seconds = 0.35").count(), 2, "{merged}");
    assert!(!merged.contains("0.349999"), "{merged}");

    // Another round trip changes nothing, and an emptied array still reads.
    let (again, _) = staged(&merged, |_| {});
    assert_eq!(again, merged);
    let (emptied, _) = staged(&merged, |group| group.transitions.clear());
    assert!(emptied.contains("transitions = []"), "{emptied}");
    assert!(emptied.contains("# A clear sky."), "{emptied}");
}
