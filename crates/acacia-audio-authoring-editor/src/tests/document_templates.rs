use crate::event::{event_template, snapshot_template};
use acacia_audio::engine::AssetReferences;
use acacia_audio::engine::Validate;
use acacia_audio::{AudioEventDefinition, AudioSnapshot};
use acacia_audio_session_editor::catalog::{EVENT_DATA_TYPE, SNAPSHOT_DATA_TYPE};

#[test]
fn templates_decode_validate_and_carry_their_type_header() {
    let event: AudioEventDefinition = toml::from_str(&event_template("step")).unwrap();
    event.validate().unwrap();
    assert_eq!(event.name, "step");
    assert_eq!(event.asset_references().count(), 0);

    let snapshot: AudioSnapshot = toml::from_str(&snapshot_template("duck")).unwrap();
    snapshot.validate().unwrap();
    assert_eq!(snapshot.name, "duck");

    assert!(event_template("step").starts_with(&format!("type = \"{EVENT_DATA_TYPE}\"")));
    assert!(snapshot_template("duck").starts_with(&format!("type = \"{SNAPSHOT_DATA_TYPE}\"")));
}
