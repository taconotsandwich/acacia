use acacia_audio::AudioSendTap;
use acacia_audio_mixer::config::AudioSidechainConfig;
use acacia_bindgen::audio_bus_gen::AudioBusEntry;

use crate::mixer::MixerPlanError;
use crate::mixer::plans::plan_remove_bus;
use crate::mixer::routing::{
    BusUse, Routing, SendChoice, parse_tap, plan_add_send, plan_add_vca, plan_clear_sidechain, plan_remove_send,
    plan_remove_vca, plan_set_parent, plan_set_send, plan_set_sidechain, plan_set_vca_member, removal_consequences,
    routing_problems,
};
use acacia_audio_session_editor::catalog::load_mixer;
use acacia_audio_session_editor::document::FieldEdit;

const MIXER: &str = r#"
type = "acacia.audio.audiomixersettings"

[[buses]]
name = "Music"
id = 1

[[buses]]
name = "Stems"
id = 2
parent = "Music"
vca = "Group"

[[buses]]
name = "Return"
id = 3

[[sends]]
source = "Stems"
target = "Return"
level = 0.5

[[vcas]]
name = "Group"
volume_db = -3.0
"#;

fn set(path: &str, value: &str) -> FieldEdit {
    FieldEdit::set(path, value)
}

fn send(source: &str, target: &str, level: f32, tap: AudioSendTap) -> SendChoice {
    SendChoice {
        source: source.to_string(),
        target: target.to_string(),
        level,
        tap,
    }
}

fn resolved() -> Vec<AudioBusEntry> {
    [("Master", 0), ("Music", 1), ("Stems", 2), ("Return", 3)]
        .into_iter()
        .map(|(name, id)| AudioBusEntry {
            name: name.to_string(),
            id,
        })
        .collect()
}

#[test]
fn a_parent_must_exist_and_may_not_close_a_cycle() {
    assert_eq!(
        plan_set_parent(MIXER, "Return", "Music").unwrap(),
        vec![set("buses[2].parent", "Music")]
    );
    assert_eq!(
        plan_set_parent(MIXER, "Stems", " ").unwrap(),
        vec![set("buses[1].parent", "Master")],
        "blank means Master"
    );
    assert!(
        plan_set_parent(MIXER, "Music", "Nowhere")
            .unwrap_err()
            .to_string()
            .contains("Nowhere")
    );
    assert!(
        plan_set_parent(MIXER, "Music", "Stems")
            .unwrap_err()
            .to_string()
            .contains("cycle")
    );
    assert!(
        plan_set_parent(MIXER, "Music", "Music")
            .unwrap_err()
            .to_string()
            .contains("cycle")
    );
    assert!(matches!(
        plan_set_parent(MIXER, "Ghost", "Music"),
        Err(MixerPlanError::MissingBus { ref bus }) if bus == "Ghost"
    ));
}

#[test]
fn a_new_send_writes_every_field_and_the_mixer_refuses_a_bad_one() {
    assert_eq!(
        plan_add_send(MIXER, &send("Music", "Return", 0.25, AudioSendTap::PreFader)).unwrap(),
        vec![
            FieldEdit::Add { path: "sends".into() },
            set("sends[1].source", "Music"),
            set("sends[1].target", "Return"),
            set("sends[1].level", "0.25"),
            set("sends[1].tap", "PreFader"),
        ]
    );
    assert!(
        plan_add_send(MIXER, &send("Stems", "Return", 1.0, AudioSendTap::PostFader))
            .unwrap_err()
            .to_string()
            .contains("duplicate send")
    );
    assert!(
        plan_add_send(MIXER, &send("Music", "Nowhere", 1.0, AudioSendTap::PostFader))
            .unwrap_err()
            .to_string()
            .contains("Nowhere")
    );
    assert!(
        plan_add_send(MIXER, &send("Music", "Return", -1.0, AudioSendTap::PostFader))
            .unwrap_err()
            .to_string()
            .contains("send level")
    );
}

#[test]
fn editing_a_send_touches_only_what_differs() {
    assert_eq!(
        plan_set_send(MIXER, 0, &send("Stems", "Return", 0.5, AudioSendTap::PreFader)).unwrap(),
        vec![set("sends[0].tap", "PreFader")]
    );
    assert_eq!(
        plan_set_send(MIXER, 0, &send("Stems", "Return", 0.75, AudioSendTap::PostFader)).unwrap(),
        vec![set("sends[0].level", "0.75")]
    );
    assert!(matches!(
        plan_set_send(MIXER, 4, &send("Stems", "Return", 0.5, AudioSendTap::PostFader)),
        Err(MixerPlanError::MissingSend { index: 4 })
    ));
    assert_eq!(
        plan_remove_send(MIXER, 0).unwrap(),
        vec![FieldEdit::Remove {
            path: "sends".into(),
            index: 0
        }]
    );
    assert!(matches!(
        plan_remove_send(MIXER, 1),
        Err(MixerPlanError::MissingSend { index: 1 })
    ));
}

#[test]
fn a_tap_is_one_of_two_names_and_blank_is_the_default() {
    assert_eq!(parse_tap("").unwrap(), AudioSendTap::PostFader);
    assert_eq!(parse_tap("PreFader").unwrap(), AudioSendTap::PreFader);
    assert!(matches!(
        parse_tap("Sideways"),
        Err(MixerPlanError::InvalidSendTap { ref value }) if value == "Sideways"
    ));
}

#[test]
fn a_sidechain_gets_its_table_first_and_clears_by_a_blank() {
    let sidechain = AudioSidechainConfig {
        key_bus: "Return".to_string(),
        ..Default::default()
    };
    let edits = plan_set_sidechain(MIXER, "Music", &sidechain).unwrap();
    assert_eq!(edits[0], set("buses[0].sidechain", "{}"));
    assert!(edits.contains(&set("buses[0].sidechain.key_bus", "Return")));
    assert!(edits.contains(&set("buses[0].sidechain.threshold_db", "-24")));
    assert_eq!(edits.len(), 6);

    let keyed = format!("{MIXER}\n[buses.sidechain]\nkey_bus = \"Music\"\n");
    assert!(
        plan_set_sidechain(
            &keyed,
            "Return",
            &AudioSidechainConfig {
                key_bus: "Nowhere".to_string(),
                ..Default::default()
            }
        )
        .unwrap_err()
        .to_string()
        .contains("Nowhere")
    );
    assert_eq!(
        plan_clear_sidechain(&keyed, "Return").unwrap(),
        vec![set("buses[2].sidechain", "")]
    );
    assert!(matches!(
        plan_clear_sidechain(MIXER, "Music"),
        Err(MixerPlanError::NoSidechain { ref bus }) if bus == "Music"
    ));
}

#[test]
fn a_vca_with_members_stays_and_membership_clears_by_a_blank() {
    assert_eq!(
        plan_add_vca(MIXER, "Duck", -6.0).unwrap(),
        vec![
            FieldEdit::Add { path: "vcas".into() },
            set("vcas[1].name", "Duck"),
            set("vcas[1].volume_db", "-6"),
        ]
    );
    assert!(
        plan_add_vca(MIXER, "Group", 0.0)
            .unwrap_err()
            .to_string()
            .contains("duplicate VCA")
    );
    assert!(matches!(
        plan_remove_vca(MIXER, "Group"),
        Err(MixerPlanError::VcaStillUsed { ref bus, .. }) if bus == "Stems"
    ));
    assert_eq!(
        plan_set_vca_member(MIXER, "Stems", "").unwrap(),
        vec![set("buses[1].vca", "")]
    );
    assert_eq!(
        plan_set_vca_member(MIXER, "Music", "Group").unwrap(),
        vec![set("buses[0].vca", "Group")]
    );
    assert!(
        plan_set_vca_member(MIXER, "Music", "Nowhere")
            .unwrap_err()
            .to_string()
            .contains("Nowhere")
    );
}

#[test]
fn removal_says_what_blocks_it_and_what_it_takes_with_it() {
    let uses = [BusUse {
        path: "assets/audio/underwater.acaciadata".to_string(),
        what: "sets its volume",
    }];
    let blocked = removal_consequences(MIXER, &resolved(), "Music", &uses)
        .unwrap()
        .join("\n");
    assert!(blocked.contains("Blocked: it is still named by the parent of 'Stems'."));
    assert!(blocked.contains("Its id 1 is retired"));
    assert!(blocked.contains("goes to 'Master'"));
    assert!(blocked.contains("underwater.acaciadata sets its volume"));

    let stems = removal_consequences(MIXER, &resolved(), "Stems", &[])
        .unwrap()
        .join("\n");
    assert!(stems.contains("a send from 'Stems' to 'Return'"));
    assert!(stems.contains("goes to 'Music'"));
    assert!(stems.contains("It leaves VCA 'Group'."));
}

#[test]
fn the_last_bus_leaves_an_empty_list_because_no_list_means_the_defaults() {
    let text = "[[buses]]\nname = \"Solo\"\nid = 4\n";
    let buses = vec![AudioBusEntry {
        name: "Solo".to_string(),
        id: 4,
    }];
    let edits = plan_remove_bus(text, &buses, "Solo").unwrap();
    assert_eq!(edits[1], set("buses", "[]"));
}

#[test]
fn every_invalid_reference_is_named_even_though_the_file_will_not_load() {
    let broken = r#"
[[buses]]
name = "Music"
id = 1
parent = "Nowhere"
vca = "Missing"

[buses.sidechain]
key_bus = "Absent"

[[sends]]
source = "Music"
target = "Gone"
level = 0.5

[[retired_buses]]
id = 9
replacement = "Vanished"
"#;
    assert!(load_mixer(broken).is_err());
    let problems = routing_problems(broken).join("\n");
    for name in ["Nowhere", "Missing", "Absent", "Gone", "Vanished"] {
        assert!(problems.contains(name), "{name} in {problems}");
    }
    assert!(Routing::of(broken).unwrap().tree().contains("Music"));
    assert!(routing_problems(MIXER).is_empty());
}

#[test]
fn a_cycle_is_a_problem_the_rules_report_and_the_tree_still_shows_it() {
    let cycle = "[[buses]]\nname = \"A\"\nid = 1\nparent = \"B\"\n\n[[buses]]\nname = \"B\"\nid = 2\nparent = \"A\"\n";
    assert!(routing_problems(cycle).join("\n").contains("cycle"));
    let tree = Routing::of(cycle).unwrap().tree();
    assert!(tree.contains("A (does not reach Master, feeds B)"), "{tree}");
}

#[test]
fn the_page_lists_the_tree_sends_and_vcas_it_reads() {
    let routing = Routing::of(MIXER).unwrap();
    assert_eq!(routing.tree(), "Master\n  Music\n    Stems [VCA Group]\n  Return");
    assert_eq!(routing.sends_text(), "0: Stems -> Return at 0.5 PostFader");
    assert_eq!(routing.vcas_text(), "Group -3 dB: Stems");
    assert_eq!(routing.sidechains_text(), "None");
    assert_eq!(routing.retired_text(), "None");
    assert_eq!(
        Routing::of("").unwrap().buses,
        acacia_audio::AudioMixerSettings::default().buses,
        "no list means the default buses"
    );
}
