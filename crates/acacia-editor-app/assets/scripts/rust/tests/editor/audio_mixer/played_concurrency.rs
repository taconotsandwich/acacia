//! The concurrency page's groups, played from the files saved: what each rule
//! stops or refuses, a steal's fade, an owner's share, the retrigger delay and
//! the ducking are heard in the mix.

use std::path::Path;

use acacia_audio_editor::audio::{AudioEventId, AudioOwnerId, EventState, Fade, Quantization};
use acacia_audio_editor::mixer::load_mixer;

use super::{MIXER_PATH, MIXER_WINDOW};
use crate::audio_authoring::audio_event::stage::{
    Stage, assert_follows, assert_level, rises_from, show_panel,
};
use crate::audio_documents::{AUDIO_WINDOW, Documents, EVENT_PATH};
use crate::managed_session_turn;

const STEP: &str = "project://assets/step.wav";
const GROUPS: &str = "mixer-concurrency-groups";
const SET: &str = "mixer-concurrency-set";
const KNOWN: &str = "sync-concurrency-known";
const PROBLEMS: &str = "sync-concurrency-problems";

const REJECTED: &str = "concurrency group rejected the new playback";
const TOO_SOON: &str = "concurrency retrigger delay has not elapsed";

const QUIET: f32 = 0.125;
const MIDDLE: f32 = 0.25;
const LOUD: f32 = 0.5;

/// What the page takes for a group, as typed.
#[derive(Clone, Copy)]
struct Group {
    max_count: &'static str,
    rule: &'static str,
    owner: &'static str,
    retrigger: &'static str,
    fade: &'static str,
    duck_scale: &'static str,
    duck_mode: &'static str,
    duck_attack: &'static str,
    duck_recovery: &'static str,
    duck_recovers: &'static str,
}

/// A group that lets everything through and leaves everything alone.
const OPEN: Group = Group {
    max_count: "8",
    rule: "prevent_new",
    owner: "false",
    retrigger: "0",
    fade: "0",
    duck_scale: "1",
    duck_mode: "age",
    duck_attack: "0",
    duck_recovery: "0",
    duck_recovers: "true",
};

/// The project's mixer once `group` is typed into its page as `Steps`.
fn saved_mixer(group: Group) -> String {
    let mut editor = Documents::package_window(MIXER_WINDOW, |_| {});
    show_panel(&mut editor, "Concurrency");
    for (id, text) in [
        ("mixer-concurrency-name", "Steps"),
        ("mixer-concurrency-max-count", group.max_count),
        ("mixer-concurrency-rule", group.rule),
        ("mixer-concurrency-owner", group.owner),
        ("mixer-concurrency-retrigger", group.retrigger),
        ("mixer-concurrency-fade", group.fade),
        ("mixer-concurrency-shape", "linear"),
        ("mixer-concurrency-duck-scale", group.duck_scale),
        ("mixer-concurrency-duck-mode", group.duck_mode),
        ("mixer-concurrency-duck-attack", group.duck_attack),
        ("mixer-concurrency-duck-recovery", group.duck_recovery),
        ("mixer-concurrency-duck-recovers", group.duck_recovers),
    ] {
        editor.type_into(id, text);
    }
    editor.click(SET);
    let shown = format!("Steps: at most {}", group.max_count);
    editor.settle("the group shows", |editor| {
        editor.shown(GROUPS).contains(&shown)
    });
    let saved = editor.disk(MIXER_PATH);
    editor.stop();
    saved
}

/// The footstep as its own window saves it into `Steps`, at each priority in turn,
/// in the project whose mixer declares the group.
fn saved_members(mixer: &str, priorities: &[&str]) -> Vec<String> {
    let declared = mixer.to_owned();
    let mut editor = Documents::package_window(AUDIO_WINDOW, move |session| {
        let path = Path::new(session.project_path()).join(MIXER_PATH);
        std::fs::write(path, declared).unwrap();
    });
    editor.open_asset(EVENT_PATH);
    show_panel(&mut editor, "Concurrency");
    let mut saved = Vec::new();
    for priority in priorities {
        let opened = editor.disk(EVENT_PATH);
        editor.type_into("sync-concurrency-groups", "Steps");
        editor.type_into("sync-concurrency-priority", priority);
        editor.click("sync-concurrency-set");
        editor.settle("the member saves", |editor| {
            editor.disk(EVENT_PATH) != opened
        });
        saved.push(editor.disk(EVENT_PATH));
    }
    editor.settle("the panel lists the member", |editor| {
        editor.shown(KNOWN).contains("Steps: footstep")
    });
    assert!(
        !editor.shown(PROBLEMS).contains("has no settings"),
        "{}",
        editor.shown(PROBLEMS)
    );
    editor.stop();
    saved
}

/// The member's rules, sounding one level.
fn sounding(stage: &Stage, member: &str, name: &str, level: f32) -> String {
    member.replace(STEP, &stage.tone_clip(name, level))
}

#[track_caller]
fn assert_refused(stage: &mut Stage, text: &str, why: &str) {
    let id = stage.create(text);
    let refusal = stage
        .events()
        .start(id, Quantization::Immediate)
        .unwrap_err()
        .to_string();
    assert!(refusal.contains(why), "{refusal}");
}

fn start_as(stage: &mut Stage, text: &str, owner: AudioOwnerId, voices: usize) -> AudioEventId {
    let id = stage.create(text);
    stage.events().set_audio_owner(id, owner).unwrap();
    stage.events().start(id, Quantization::Immediate).unwrap();
    stage.settle_voices(voices);
    id
}

#[test]
fn a_saved_stop_oldest_group_takes_the_oldest_over_its_steal_fade() {
    const FADE: usize = 4_800;
    let _turn = managed_session_turn();
    let mixer = saved_mixer(Group {
        max_count: "2",
        rule: "stop_oldest",
        fade: "0.1",
        ..OPEN
    });
    let member = &saved_members(&mixer, &["128"])[0];

    let mut stage = Stage::with(load_mixer(&mixer).unwrap());
    let first = sounding(&stage, member, "first", QUIET);
    let second = sounding(&stage, member, "second", MIDDLE);
    let third = sounding(&stage, member, "third", LOUD);
    let oldest = stage.start(&first, 1);
    let middle = stage.start(&second, 2);
    assert_level(stage.rest(1_024), QUIET + MIDDLE, "two within the count");

    let newest = stage.start(&third, 3);
    assert_eq!(stage.events().state(oldest), EventState::Stopping);
    let heard = stage.play(FADE + 1_024);
    assert_follows(&heard, 0, FADE, |frame| {
        QUIET * (1.0 - frame as f32 / FADE as f32) + MIDDLE + LOUD
    });
    assert_level(heard[FADE + 512], MIDDLE + LOUD, "the oldest has gone");
    stage.settle_voices(2);
    assert_eq!(stage.events().state(oldest), EventState::Stopped);
    assert_eq!(stage.events().state(middle), EventState::Playing);
    assert_eq!(stage.events().state(newest), EventState::Playing);
}

#[test]
fn a_saved_group_limited_to_its_owner_counts_each_owner_apart() {
    let _turn = managed_session_turn();
    let mixer = saved_mixer(Group {
        max_count: "1",
        owner: "true",
        ..OPEN
    });
    let member = &saved_members(&mixer, &["128"])[0];

    let mut stage = Stage::with(load_mixer(&mixer).unwrap());
    let first = sounding(&stage, member, "first", QUIET);
    let second = sounding(&stage, member, "second", LOUD);
    let one = stage.events().register_audio_owner().unwrap();
    let two = stage.events().register_audio_owner().unwrap();
    start_as(&mut stage, &first, one, 1);

    let again = stage.create(&second);
    stage.events().set_audio_owner(again, one).unwrap();
    let refusal = stage
        .events()
        .start(again, Quantization::Immediate)
        .unwrap_err()
        .to_string();
    assert!(refusal.contains(REJECTED), "{refusal}");
    assert_level(stage.rest(1_024), QUIET, "its owner is at the count");

    start_as(&mut stage, &second, two, 2);
    assert_level(
        stage.rest(1_024),
        QUIET + LOUD,
        "the other owner has its own",
    );
}

#[test]
fn a_saved_retrigger_delay_refuses_until_it_has_passed() {
    const DELAY: usize = 4_800;
    let _turn = managed_session_turn();
    let mixer = saved_mixer(Group {
        retrigger: "0.1",
        ..OPEN
    });
    let member = &saved_members(&mixer, &["128"])[0];

    let mut stage = Stage::with(load_mixer(&mixer).unwrap());
    let first = sounding(&stage, member, "first", QUIET);
    let second = sounding(&stage, member, "second", LOUD);
    stage.start(&first, 1);
    assert_refused(&mut stage, &second, TOO_SOON);
    assert_level(stage.rest(DELAY - 1_024), QUIET, "still too soon to hear");
    assert_refused(&mut stage, &second, TOO_SOON);

    stage.rest(2_048);
    stage.start(&second, 2);
    assert_level(stage.rest(1_024), QUIET + LOUD, "the delay has passed");
}

#[test]
fn saved_ducking_lowers_the_older_sound_and_lets_it_recover() {
    const ATTACK: usize = 4_800;
    const RECOVERY: usize = 19_200;
    let _turn = managed_session_turn();
    let mixer = saved_mixer(Group {
        duck_scale: "0.5",
        duck_attack: "0.1",
        duck_recovery: "0.4",
        ..OPEN
    });
    let member = &saved_members(&mixer, &["128"])[0];

    let mut stage = Stage::with(load_mixer(&mixer).unwrap());
    let older = sounding(&stage, member, "older", LOUD);
    let newer = sounding(&stage, member, "newer", MIDDLE);
    stage.start(&older, 1);
    assert_level(stage.rest(1_024), LOUD, "alone it is whole");

    let newest = stage.start(&newer, 2);
    let heard = stage.play(ATTACK + 1_024);
    assert_follows(&heard, 0, ATTACK, |frame| {
        MIDDLE + LOUD * (1.0 - 0.5 * frame as f32 / ATTACK as f32)
    });
    assert_level(
        heard[ATTACK + 512],
        MIDDLE + 0.5 * LOUD,
        "the older is down",
    );

    stage.events().stop(newest, Fade::NONE).unwrap();
    let heard = stage.play(RECOVERY + 2_048);
    let from = rises_from(&heard);
    assert_follows(&heard, from, RECOVERY, |frame| {
        LOUD * (0.5 + 0.5 * frame as f32 / RECOVERY as f32)
    });
    assert_level(*heard.last().unwrap(), LOUD, "it has recovered");
}

#[test]
fn saved_ducking_that_may_not_recover_stays_down() {
    let _turn = managed_session_turn();
    let mixer = saved_mixer(Group {
        duck_scale: "0.5",
        duck_recovers: "false",
        ..OPEN
    });
    let member = &saved_members(&mixer, &["128"])[0];

    let mut stage = Stage::with(load_mixer(&mixer).unwrap());
    let older = sounding(&stage, member, "older", LOUD);
    let newer = sounding(&stage, member, "newer", MIDDLE);
    stage.start(&older, 1);
    let newest = stage.start(&newer, 2);
    assert_level(stage.rest(1_024), MIDDLE + 0.5 * LOUD, "the older is down");

    stage.events().stop(newest, Fade::NONE).unwrap();
    stage.rest(1_024);
    stage.settle_voices(1);
    assert_level(stage.rest(4_096), 0.5 * LOUD, "it stays down");
}

#[test]
fn saved_ducking_by_priority_lowers_the_lower_priority_whatever_its_age() {
    let _turn = managed_session_turn();
    let mixer = saved_mixer(Group {
        duck_scale: "0.5",
        duck_mode: "priority",
        ..OPEN
    });
    let members = saved_members(&mixer, &["200", "100"]);

    let mut stage = Stage::with(load_mixer(&mixer).unwrap());
    let high = sounding(&stage, &members[0], "high", LOUD);
    let low = sounding(&stage, &members[1], "low", MIDDLE);
    stage.start(&high, 1);
    stage.start(&low, 2);
    assert_level(
        stage.rest(1_024),
        LOUD + 0.5 * MIDDLE,
        "the newer is the lower",
    );
}

#[test]
fn a_saved_stop_lowest_priority_group_goes_by_the_priority_each_event_saved() {
    let _turn = managed_session_turn();
    let mixer = saved_mixer(Group {
        max_count: "1",
        rule: "stop_lowest_priority",
        ..OPEN
    });
    let members = saved_members(&mixer, &["200", "100"]);

    let mut stage = Stage::with(load_mixer(&mixer).unwrap());
    let high = sounding(&stage, &members[0], "high", LOUD);
    let low = sounding(&stage, &members[1], "low", MIDDLE);
    let lower = stage.start(&low, 1);
    assert_level(stage.rest(1_024), MIDDLE, "the only one");

    let higher = stage.create(&high);
    stage
        .events()
        .start(higher, Quantization::Immediate)
        .unwrap();
    stage.rest(1_024);
    stage.settle_voices(1);
    assert_level(stage.rest(1_024), LOUD, "the higher takes its place");
    assert_eq!(stage.events().state(lower), EventState::Stopped);

    assert_refused(&mut stage, &low, REJECTED);
    assert_level(stage.rest(1_024), LOUD, "the lower is not heard");
    assert_eq!(stage.events().state(higher), EventState::Playing);
}
