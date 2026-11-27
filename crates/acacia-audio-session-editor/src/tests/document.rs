use crate::document::{document_table, merge_document};
use acacia_audio::{AudioEventDefinition, AudioStateEntry, AudioStateGroup};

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
