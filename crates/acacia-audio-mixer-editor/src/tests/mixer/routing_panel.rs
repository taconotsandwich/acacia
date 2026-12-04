//! The verdict the routing page shows while a field is typed into.

use super::{ATTACK, BUS, KEY_BUS, RATIO, RELEASE, RoutingPanel, THRESHOLD};

const MIXER: &str =
    "type = \"AudioMixerSettings\"\n\n[[buses]]\nname = \"Music\"\nid = 1\n\n[[buses]]\nname = \"Voice\"\nid = 2\n";

#[test]
fn a_sidechain_field_checks_the_sidechain_it_feeds() {
    let mut panel = RoutingPanel::default();
    panel.inputs.insert(BUS.to_string(), "Music".to_string());
    panel.inputs.insert(KEY_BUS.to_string(), "Voice".to_string());
    for id in [KEY_BUS, THRESHOLD, RATIO, ATTACK, RELEASE] {
        assert_eq!(panel.check_of(MIXER, id), "Set sidechain of bus Music: valid.", "{id}");
    }
    panel.inputs.insert(RATIO.to_string(), "steep".to_string());
    assert_eq!(panel.check_of(MIXER, THRESHOLD), "'steep' is not a ratio.");
}
