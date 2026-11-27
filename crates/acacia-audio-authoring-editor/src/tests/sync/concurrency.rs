//! Concurrency settings, their conflicts, and their round trip.

use acacia_audio::{
    AudioConfig, AudioEventDefinition, ConcurrencySettings, EventCommand, Instrument, StealingMode,
};
use acacia_audio_mixer::config::ConcurrencyGroupConfig;

use super::concurrency::{ConcurrencyForm, concurrency_problems, known_groups};
use super::tests::{EVENT, event, merged};

const VOICES: u32 = 512;

fn form(groups: &str, max_instances: &str, priority: &str, stealing: &str) -> ConcurrencyForm {
    ConcurrencyForm {
        groups: groups.to_string(),
        max_instances: max_instances.to_string(),
        priority: priority.to_string(),
        stealing: stealing.to_string(),
    }
}

/// `form` on the fixture event, held to what the runtime accepts.
fn applied(form: &ConcurrencyForm) -> Result<AudioEventDefinition, String> {
    let mut event = event();
    form.apply(&mut event)?;
    event.validate().map_err(|error| error.to_string())?;
    Ok(event)
}

fn group(name: &str, max_count: u32) -> ConcurrencyGroupConfig {
    ConcurrencyGroupConfig {
        name: name.to_string(),
        settings: ConcurrencySettings {
            max_count,
            ..Default::default()
        },
    }
}

fn messages(
    event: &AudioEventDefinition,
    others: &[(String, AudioEventDefinition)],
    voices: u32,
) -> Vec<String> {
    // Every group the event joins is declared, and holds whatever it could ask.
    let concurrency = event
        .concurrency
        .iter()
        .map(|name| group(name, 4096))
        .collect();
    let mixer = AudioConfig {
        virtual_voices: voices,
        concurrency,
        ..Default::default()
    };
    concurrency_problems(event, others, &mixer)
        .iter()
        .map(ToString::to_string)
        .collect()
}

fn other(
    path: &str,
    change: impl FnOnce(&mut AudioEventDefinition),
) -> (String, AudioEventDefinition) {
    let mut document = event();
    document.name = "other".to_string();
    change(&mut document);
    (path.to_string(), document)
}

#[test]
fn the_form_shows_what_it_applies() {
    let typed = form("music\nWet, slick stone\n石畳", "2", "200", "quietest");
    let event = applied(&typed).unwrap();
    assert_eq!(event.concurrency, ["music", "Wet, slick stone", "石畳"]);
    assert_eq!(event.max_instances, 2);
    assert_eq!(event.priority, 200);
    assert_eq!(event.stealing, StealingMode::Quietest);
    assert_eq!(ConcurrencyForm::of(&event), typed);

    // Blank lines hold no group.
    let event = applied(&form("\nmusic\n\n", "1", "0", "none")).unwrap();
    assert_eq!(event.concurrency, ["music"]);
    let event = applied(&form("", "255", "255", "oldest")).unwrap();
    assert!(event.concurrency.is_empty());
    assert_eq!(event.max_instances, 255);
}

#[test]
fn what_the_runtime_refuses_is_refused() {
    let refused = |typed: ConcurrencyForm, reason: &str| {
        let error = applied(&typed).unwrap_err();
        assert!(error.contains(reason), "{error}");
    };
    refused(form("", "0", "128", "none"), "max_instances");
    refused(
        form("", "256", "128", "none"),
        "'256' is not a whole number",
    );
    refused(form("", "-1", "128", "none"), "'-1' is not a whole number");
    refused(form("", "four", "128", "none"), "Instance limit 'four'");
    refused(form("", "1", "256", "none"), "Priority '256'");
    refused(
        form("", "1", "128", "newest"),
        "'newest' is not a stealing mode",
    );
    refused(form("music\nmusic", "1", "128", "none"), "duplicate");

    let eight: Vec<String> = (0..8).map(|index| format!("g{index}")).collect();
    assert_eq!(
        applied(&form(&eight.join("\n"), "1", "128", "none"))
            .unwrap()
            .concurrency,
        eight
    );
    let nine = format!("{}\ng8", eight.join("\n"));
    refused(form(&nine, "1", "128", "none"), "at most eight");

    let longest = "g".repeat(256);
    assert!(applied(&form(&longest, "1", "128", "none")).is_ok());
    let longer = "g".repeat(257);
    refused(form(&longer, "1", "128", "none"), "256");
}

#[test]
fn names_that_only_look_alike_are_reported() {
    let mut event = event();
    event.concurrency = vec![
        "Music".to_string(),
        "music".to_string(),
        " voices".to_string(),
    ];
    let lines = messages(&event, &[], VOICES);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("'Music' and 'music'"), "{lines:?}");

    let elsewhere = [other("assets/audio/other.acaciadata", |document| {
        document.concurrency = vec!["voices".to_string(), "Music".to_string()];
    })];
    let lines = messages(&event, &elsewhere, VOICES);
    let joined = lines.join("\n");
    assert!(
        joined.contains("assets/audio/other.acaciadata joins 'voices'"),
        "{joined}"
    );
    assert!(
        joined.contains("joins 'Music', which looks like 'music'"),
        "{joined}"
    );

    // The very same name is the same group, and is no conflict.
    event.concurrency = vec!["voices".to_string()];
    assert_eq!(messages(&event, &elsewhere, VOICES), Vec::<String>::new());
}

#[test]
fn another_event_of_the_same_name_with_other_limits_is_reported() {
    let event = event();
    let same_settings = [other("assets/audio/twin.acaciadata", |document| {
        document.name = event.name.clone();
    })];
    assert_eq!(
        messages(&event, &same_settings, VOICES),
        Vec::<String>::new()
    );

    let other_limit = [other("assets/audio/twin.acaciadata", |document| {
        document.name = event.name.clone();
        document.max_instances = 9;
    })];
    let lines = messages(&event, &other_limit, VOICES);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].contains("assets/audio/twin.acaciadata is also named"),
        "{lines:?}"
    );
    assert!(lines[0].contains("a limit of 9"), "{lines:?}");

    let other_stealing = [other("assets/audio/twin.acaciadata", |document| {
        document.name = event.name.clone();
        document.stealing = StealingMode::Oldest;
    })];
    let lines = messages(&event, &other_stealing, VOICES);
    assert!(lines[0].contains("oldest stealing"), "{lines:?}");

    // Another name counts on its own, whatever its limit.
    let other_name = [other("assets/audio/other.acaciadata", |document| {
        document.max_instances = 9;
    })];
    assert_eq!(messages(&event, &other_name, VOICES), Vec::<String>::new());
}

#[test]
fn a_limit_above_the_voices_is_reported_on_what_plays_voices() {
    let mut event = event();
    event.max_instances = 8;
    assert_eq!(messages(&event, &[], 8), Vec::<String>::new());
    let lines = messages(&event, &[], 7);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("above the 7 voices"), "{lines:?}");

    // A command holds no voice.
    event.instrument = Instrument::Command {
        command: EventCommand::SetGlobalParameter {
            parameter: "a".to_string(),
            value: 1.0,
        },
    };
    assert_eq!(messages(&event, &[], 7), Vec::<String>::new());
}

#[test]
fn the_known_groups_name_their_events() {
    let mut event = event();
    event.concurrency = vec!["music".to_string()];
    let others = [
        other("assets/audio/b.acaciadata", |document| {
            document.name = "b".to_string();
            document.concurrency = vec!["music".to_string(), "voices".to_string()];
        }),
        other("assets/audio/a.acaciadata", |document| {
            document.name = "a".to_string();
            document.concurrency = vec!["music".to_string()];
        }),
    ];
    assert_eq!(
        known_groups(&event, &others),
        ["music: a, b, footstep", "voices: b"]
    );
    assert_eq!(
        known_groups(&super::tests::event(), &[]),
        Vec::<String>::new()
    );
}

#[test]
fn the_settings_round_trip_through_the_document() {
    for stealing in ["none", "oldest", "quietest"] {
        let typed = form("music\nvoices", "2", "200", stealing);
        let text = merged(EVENT, |event| typed.apply(event).unwrap());
        assert!(text.contains("# Footsteps on every surface."), "{text}");
        let read: AudioEventDefinition = toml::from_str(&text).unwrap();
        assert_eq!(ConcurrencyForm::of(&read), typed);
        read.validate().unwrap();
    }
    // Leaving every group leaves no key behind.
    let joined = merged(EVENT, |event| event.concurrency = vec!["music".to_string()]);
    assert!(joined.contains("concurrency"), "{joined}");
    let left = merged(&joined, |event| event.concurrency.clear());
    assert!(!left.contains("concurrency"), "{left}");
}

#[test]
fn a_group_the_mixer_leaves_out_or_keeps_too_small_is_a_conflict() {
    let mut joined = event();
    joined.concurrency = vec!["Steps".to_string(), "Voices".to_string()];
    joined.max_instances = 4;
    let mixer = AudioConfig {
        concurrency: vec![group("Steps", 2)],
        ..Default::default()
    };
    let shown: Vec<String> = concurrency_problems(&joined, &[], &mixer)
        .iter()
        .map(ToString::to_string)
        .collect();
    assert_eq!(shown.len(), 2, "{shown:?}");
    assert!(
        shown[0].contains("cannot be reached in 'Steps'"),
        "{shown:?}"
    );
    assert!(shown[1].contains("'Voices' has no settings"), "{shown:?}");
}
