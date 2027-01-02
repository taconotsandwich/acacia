//! Concurrency groups: what a plan writes, how a group reads, and what conflicts.

use acacia_audio::{
    AudioConcurrencyDucking, AudioConcurrencyRule, AudioConcurrencySettings, AudioDuckingMode, AudioEventDefinition,
    AudioFade, AudioMixerSettings, CurveShape,
};
use acacia_audio_mixer::config::ConcurrencyGroupConfig;

use crate::mixer::MixerPlanError;
use crate::mixer::concurrency::{
    event_group_problems, group_problems, group_settings, groups_text, parse_ducking_mode, parse_rule,
    parse_steal_shape, plan_remove_group, plan_set_group,
};
use acacia_audio_session_editor::catalog::load_mixer;
use acacia_audio_session_editor::document::FieldEdit;

const BARE: &str = "type = \"acacia.audio.audiomixersettings\"\n";
const HELD: &str = "type = \"acacia.audio.audiomixersettings\"\n\n[[concurrency]]\nname = \"Steps\"\n\n[concurrency.settings]\nmax_count = 2\n\n[concurrency.settings.ducking]\nvolume_scale = 0.5\n";
const NAMELESS: &str = "type = \"acacia.audio.audiomixersettings\"\n\n[[concurrency]]\nname = \"Steps\"\n";

const EVENT: &str = "type = \"acacia.audio.audioevent\"\nname = \"step\"\nbus = \"Master\"\npriority = 128\nmax_instances = 1\nstealing = \"none\"\n\n[instrument]\ntype = \"single\"\nclip = \"project://assets/step.wav\"\n";

fn settings() -> AudioConcurrencySettings {
    AudioConcurrencySettings::default()
        .with_max_count(3)
        .with_rule(AudioConcurrencyRule::StopOldest)
        .with_limit_to_owner(true)
        .with_retrigger_seconds(0.25)
        .with_steal_fade(AudioFade::new(0.5, CurveShape::SCurve))
        .with_ducking(
            AudioConcurrencyDucking::default()
                .with_volume_scale(0.5)
                .with_mode(AudioDuckingMode::Priority)
                .with_attack_seconds(0.125)
                .with_recovery_seconds(0.75)
                .with_can_recover(false),
        )
}

fn values(index: usize) -> Vec<FieldEdit> {
    let path = format!("concurrency[{index}].settings");
    [
        ("max_count", "3"),
        ("rule", "stop_oldest"),
        ("limit_to_owner", "true"),
        ("retrigger_seconds", "0.25"),
        ("steal_fade.seconds", "0.5"),
        ("steal_fade.shape", "s_curve"),
        ("ducking.volume_scale", "0.5"),
        ("ducking.mode", "priority"),
        ("ducking.attack_seconds", "0.125"),
        ("ducking.recovery_seconds", "0.75"),
        ("ducking.can_recover", "false"),
    ]
    .into_iter()
    .map(|(key, value)| FieldEdit::set(format!("{path}.{key}"), value))
    .collect()
}

#[test]
fn a_new_group_is_planned_whole_and_a_declared_one_in_place() {
    let mut first = vec![
        FieldEdit::Add {
            path: "concurrency".into(),
        },
        FieldEdit::set("concurrency[0].name", "Steps"),
    ];
    first.extend(values(0));
    assert_eq!(plan_set_group(BARE, "Steps", settings()).unwrap(), first);

    // A hand-written group that left out a table gets it first.
    let mut held = vec![FieldEdit::set("concurrency[0].settings.steal_fade", "{}")];
    held.extend(values(0));
    assert_eq!(plan_set_group(HELD, "Steps", settings()).unwrap(), held);

    let mut bare = vec![FieldEdit::set("concurrency[0].settings", "{}")];
    bare.extend(values(0));
    assert_eq!(plan_set_group(NAMELESS, "Steps", settings()).unwrap(), bare);

    let mut second = vec![
        FieldEdit::Add {
            path: "concurrency".into(),
        },
        FieldEdit::set("concurrency[1].name", "Wind"),
    ];
    second.extend(values(1));
    assert_eq!(plan_set_group(HELD, "Wind", settings()).unwrap(), second);
}

#[test]
fn what_the_runtime_refuses_plans_nothing() {
    let zero = settings().with_max_count(0);
    assert!(plan_set_group(BARE, "Steps", zero).is_err());
    let loud = settings().with_ducking(settings().ducking.with_volume_scale(2.0));
    assert!(plan_set_group(BARE, "Steps", loud).is_err());
    assert!(plan_set_group(BARE, " ", settings()).is_err());
}

#[test]
fn removing_needs_the_group_and_names_its_place() {
    assert_eq!(
        plan_remove_group(HELD, "Steps").unwrap(),
        vec![FieldEdit::Remove {
            path: "concurrency".into(),
            index: 0,
        }]
    );
    let refused = plan_remove_group(HELD, "Wind").unwrap_err();
    assert!(
        matches!(refused, MixerPlanError::MissingConcurrencyGroup { ref name } if name == "Wind"),
        "{refused}"
    );
}

#[test]
fn a_group_reads_as_the_file_holds_it_and_defaults_when_it_does_not() {
    let config = load_mixer(HELD).unwrap();
    assert_eq!(group_settings(&config, "Steps").max_count, 2);
    assert_eq!(group_settings(&config, "Wind"), AudioConcurrencySettings::default());
    assert_eq!(groups_text(BARE), "No concurrency groups.");
    assert_eq!(
        groups_text(HELD),
        "Steps: at most 2, prevent_new, ducks by 0.5 on age, attack 0 s, recovery 0 s"
    );
    assert_eq!(groups_text(NAMELESS), "Steps: at most 1, prevent_new");
}

#[test]
fn the_names_the_page_takes_are_the_files() {
    for (text, rule) in [
        ("prevent_new", AudioConcurrencyRule::PreventNew),
        ("stop_oldest", AudioConcurrencyRule::StopOldest),
        (
            "stop_farthest_then_prevent_new",
            AudioConcurrencyRule::StopFarthestThenPreventNew,
        ),
        (
            "stop_farthest_then_oldest",
            AudioConcurrencyRule::StopFarthestThenOldest,
        ),
        ("stop_lowest_priority", AudioConcurrencyRule::StopLowestPriority),
        ("stop_quietest", AudioConcurrencyRule::StopQuietest),
        (
            "stop_lowest_priority_then_prevent_new",
            AudioConcurrencyRule::StopLowestPriorityThenPreventNew,
        ),
    ] {
        assert_eq!(parse_rule(text).unwrap(), rule);
    }
    assert!(matches!(
        parse_rule("sudden"),
        Err(MixerPlanError::InvalidNamedValue { ref value, expected, .. })
            if value == "sudden" && expected.contains("stop_quietest")
    ));
    assert_eq!(parse_steal_shape("ease_out").unwrap(), CurveShape::EaseOut);
    assert!(matches!(
        parse_steal_shape("sudden"),
        Err(MixerPlanError::InvalidNamedValue { .. })
    ));
    assert_eq!(parse_ducking_mode("distance").unwrap(), AudioDuckingMode::Distance);
    assert!(matches!(
        parse_ducking_mode("sudden"),
        Err(MixerPlanError::InvalidNamedValue { .. })
    ));
}

fn group(settings: AudioConcurrencySettings) -> ConcurrencyGroupConfig {
    ConcurrencyGroupConfig {
        name: "Steps".to_string(),
        settings,
    }
}

fn joining(groups: &[&str], max_instances: u8) -> AudioEventDefinition {
    let mut event: AudioEventDefinition = toml::from_str(EVENT).unwrap();
    event.concurrency = groups.iter().map(|name| name.to_string()).collect();
    event.max_instances = max_instances;
    event
}

fn problems(settings: AudioConcurrencySettings, events: &[AudioEventDefinition]) -> Vec<String> {
    let config = AudioMixerSettings::default()
        .with_concurrency(vec![group(settings)])
        .with_virtual_voices(8);
    let events: Vec<(String, AudioEventDefinition)> = events
        .iter()
        .map(|event| ("assets/step.acaciadata".to_string(), event.clone()))
        .collect();
    group_problems(&config, &events)
}

#[test]
fn settings_that_work_against_each_other_show() {
    let step = joining(&["Steps"], 1);
    let quiet = AudioConcurrencySettings::default().with_max_count(2);
    assert_eq!(
        problems(quiet, std::slice::from_ref(&step)),
        Vec::<String>::new(),
        "settings that agree say nothing"
    );

    for (settings, shown) in [
        (quiet.with_max_count(9), "above the 8 voices"),
        (
            quiet.with_steal_fade(AudioFade::new(0.5, CurveShape::Linear)),
            "its steal fade never runs",
        ),
        (
            quiet
                .with_max_count(1)
                .with_ducking(AudioConcurrencyDucking::default().with_volume_scale(0.5)),
            "nothing to duck",
        ),
        (
            quiet.with_ducking(AudioConcurrencyDucking::default().with_attack_seconds(0.5)),
            "so nothing ducks",
        ),
        (
            quiet.with_ducking(
                AudioConcurrencyDucking::default()
                    .with_volume_scale(0.5)
                    .with_recovery_seconds(0.5)
                    .with_can_recover(false),
            ),
            "its recovery time never runs",
        ),
    ] {
        let lines = problems(settings, std::slice::from_ref(&step));
        assert_eq!(lines.len(), 1, "{shown}: {lines:?}");
        assert!(lines[0].contains(shown), "{shown}: {lines:?}");
    }
}

#[test]
fn groups_and_events_that_do_not_meet_show() {
    let quiet = AudioConcurrencySettings::default().with_max_count(2);
    let lines = problems(quiet, &[]);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("No event joins 'Steps'"), "{lines:?}");

    let lines = problems(quiet, &[joining(&["Steps", "Wind"], 1)]);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].starts_with("assets/step.acaciadata: 'Wind' has no settings"),
        "{lines:?}"
    );

    let lines = problems(quiet, &[joining(&["Steps"], 4)]);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("A limit of 4 cannot be reached"), "{lines:?}");

    // Per owner, the group's count is not the whole game's.
    let owned = quiet.with_limit_to_owner(true);
    assert_eq!(
        event_group_problems(&joining(&["Steps"], 4), &[group(owned)]),
        Vec::new()
    );
}
