//! Snapshot entries against a mixer, and an audition held to the runtime's own
//! mix: a render through the same mixer, and the numbers the runtime's tests pin.

use acacia_audio::{ActiveSnapshot, AudioFade, AudioSnapshot, blend};
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;

use crate::mixer::console::MixSource;
use crate::mixer::live_rack::{LiveRack, LiveTarget};
use crate::mixer::snapshot_mix::{
    BusChange, Layer, audition, audition_text, entries_text, plan_remove_bus_volume, plan_remove_effect_value,
    plan_set_bus_volume, plan_set_effect_value,
};
use crate::mixer::{MixerDocumentError, MixerPlanError};

use super::console::{AUDITION, BLOCK, Game};

const MIXER: &str = "type = \"acacia.audio.audiomixersettings\"\n\n[master]\nvolume_db = 0.0\n\n[[buses]]\nname = \"Music\"\nid = 1\n\n[[buses.effects]]\ntype = \"Gain\"\n\n[[buses]]\nname = \"Voice\"\nid = 2\n";
const DRY: &str = "type = \"acacia.audio.audiomixersettings\"\n\n\
                   [master]\nvolume_db = 0.0\n\n[[buses]]\nname = \"Music\"\nid = 1\n";
const DOCUMENT: &str = "# ducks the band\ntype = \"acacia.audio.audiosnapshot\"\nname = \"duck\"\npriority = 1\nfuture_key = \"kept\"\nfade_in_seconds = 0.25\n";

fn read(text: &str) -> AudioSnapshot {
    toml::from_str(text).unwrap()
}

fn volumes(name: &str, priority: u8, db: f32) -> AudioSnapshot {
    AudioSnapshot {
        name: name.to_string(),
        priority,
        bus_volumes: vec![("Music".to_string(), db)],
        effect_params: Vec::new(),
        fade_in_seconds: 0.0,
        fade_out_seconds: 0.0,
    }
}

fn gains(name: &str, priority: u8, db: f32) -> AudioSnapshot {
    AudioSnapshot {
        bus_volumes: Vec::new(),
        effect_params: vec![("Music".to_string(), 0, 0, db)],
        ..volumes(name, priority, 0.0)
    }
}

fn layer(snapshot: AudioSnapshot, weight: f32) -> Layer {
    Layer { snapshot, weight }
}

fn change_on_music(changes: &[BusChange]) -> f32 {
    changes
        .iter()
        .find(|change| change.bus == "Music")
        .and_then(|change| change.db)
        .unwrap()
}

fn close(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 0.05, "{actual} dB is not {expected} dB");
}

#[test]
fn entries_reach_the_file_and_leave_the_rest_of_it() {
    let text = plan_set_bus_volume(DOCUMENT, MIXER, "Music", -6.0).unwrap();
    let text = plan_set_bus_volume(&text, MIXER, "Master", -1.5).unwrap();
    let text = plan_set_effect_value(&text, MIXER, "Music", 0, "gain_db", -12.0).unwrap();
    let snapshot = read(&text);
    assert_eq!(
        snapshot.bus_volumes,
        vec![("Music".to_string(), -6.0), ("Master".to_string(), -1.5)]
    );
    assert_eq!(snapshot.effect_params, vec![("Music".to_string(), 0, 0, -12.0)]);
    assert_eq!(snapshot.fade_in_seconds, 0.25);
    assert!(text.contains("# ducks the band"));
    assert!(text.contains("future_key = \"kept\""));

    // What the file holds reads back as the same entries in a new session.
    let shown = entries_text(&text, MIXER).unwrap();
    assert!(shown.contains("Fades in over 0.25 s"), "{shown}");
    assert!(shown.contains("Volume 0: Music -6 dB"), "{shown}");
    assert!(shown.contains("Volume 1: Master -1.5 dB"), "{shown}");
    assert!(
        shown.contains("Effect 0: Music effect 0, Gain gain_db = -12"),
        "{shown}"
    );

    // A second value for an entry replaces it rather than stacking.
    let again = plan_set_bus_volume(&text, MIXER, "Music", -3.0).unwrap();
    let again = plan_set_effect_value(&again, MIXER, "Music", 0, "gain_db", -9.0).unwrap();
    let snapshot = read(&again);
    assert_eq!(snapshot.bus_volumes[0], ("Music".to_string(), -3.0));
    assert_eq!(snapshot.effect_params, vec![("Music".to_string(), 0, 0, -9.0)]);

    let fewer = plan_remove_bus_volume(&again, 0).unwrap();
    let fewer = plan_remove_effect_value(&fewer, 0).unwrap();
    let snapshot = read(&fewer);
    assert_eq!(snapshot.bus_volumes, vec![("Master".to_string(), -1.5)]);
    assert!(snapshot.effect_params.is_empty());
    assert!(fewer.contains("future_key = \"kept\""));
}

#[test]
fn entries_the_mixer_cannot_hold_are_refused() {
    let refused = plan_set_bus_volume(DOCUMENT, MIXER, "Band", -6.0).unwrap_err();
    assert!(
        matches!(
            refused,
            MixerDocumentError::Plan(MixerPlanError::MissingBus { ref bus }) if bus == "Band"
        ),
        "{refused}"
    );
    let refused = plan_set_bus_volume(DOCUMENT, MIXER, "Music", f32::NAN).unwrap_err();
    assert!(refused.to_string().contains("must be finite"), "{refused}");
    let refused = plan_set_effect_value(DOCUMENT, MIXER, "Voice", 0, "gain_db", -6.0).unwrap_err();
    assert!(
        matches!(
            refused,
            MixerDocumentError::MissingBusEffect { ref bus, slot: 0 } if bus == "Voice"
        ),
        "{refused}"
    );
    let refused = plan_set_effect_value(DOCUMENT, MIXER, "Music", 0, "pitch", -6.0).unwrap_err();
    assert!(
        matches!(
            refused,
            MixerDocumentError::Plan(MixerPlanError::MissingParameter { ref available, .. })
                if available.contains("gain_db")
        ),
        "{refused}"
    );
    let refused = plan_set_effect_value(DOCUMENT, MIXER, "Music", 0, "gain_db", 90.0).unwrap_err();
    assert!(
        matches!(
            refused,
            MixerDocumentError::Plan(MixerPlanError::ParameterOutOfRange { .. })
        ),
        "{refused}"
    );
    let refused = plan_remove_bus_volume(DOCUMENT, 0).unwrap_err();
    assert!(
        matches!(refused, MixerDocumentError::MissingBusVolume { index: 0 }),
        "{refused}"
    );
    let refused = plan_remove_effect_value(DOCUMENT, 0).unwrap_err();
    assert!(
        matches!(refused, MixerDocumentError::MissingEffectValue { index: 0 }),
        "{refused}"
    );
}

#[test]
fn an_entry_the_mixer_has_lost_is_shown_and_stays() {
    let text = plan_set_bus_volume(DOCUMENT, MIXER, "Music", -6.0).unwrap();
    let text = plan_set_effect_value(&text, MIXER, "Music", 0, "gain_db", -12.0).unwrap();
    let without = "type = \"acacia.audio.audiomixersettings\"\n\n[[buses]]\nname = \"Voice\"\nid = 2\n";
    let shown = entries_text(&text, without).unwrap();
    assert!(shown.contains("the mixer declares no such bus"), "{shown}");
    assert!(shown.contains("kept as written"), "{shown}");
    let snapshot = read(&text);
    assert_eq!(snapshot.bus_volumes.len(), 1);
    assert_eq!(snapshot.effect_params.len(), 1);
}

/// `layers` through the runtime directly: a held signal, the sample at the end
/// of the fades, as a game would have it. Nothing of the audition is on this path.
fn played(mixer: &str, layers: &[(AudioSnapshot, f32)]) -> f32 {
    let frames = 8 * AUDITION;
    let game = Game::of(mixer, vec![0.5; frames]);
    {
        let mut audio = game.audio.borrow_mut();
        let reached = 4.0;
        for (snapshot, weight) in layers {
            audio.1.register_snapshot(snapshot).unwrap();
            audio
                .1
                .activate_snapshot(&snapshot.name, AudioFade::linear(reached / weight))
                .unwrap();
        }
    }
    let mut last = 0.0;
    for _ in 0..(4_000 / BLOCK) {
        let mut audio = game.audio.borrow_mut();
        audio.1.update_snapshots().unwrap();
        last = *audio.0.render(BLOCK).unwrap().last().unwrap();
    }
    20.0 * (last / 0.5).log10()
}

#[test]
fn an_audition_is_the_runtime_blend_of_bus_volumes() {
    let low = volumes("low", 1, -12.0);
    let top = volumes("top", 2, -3.0);
    let changes = audition(DRY, &[layer(low.clone(), 1.0), layer(top.clone(), 0.25)]).unwrap();
    let heard = change_on_music(&changes);
    close(heard, -9.75);
    close(heard, played(DRY, &[(low.clone(), 1.0), (top.clone(), 0.25)]));
    assert_eq!(audition_text(&changes[..1]), format!("Music: {heard:+.2} dB"));

    // The runtime's mix shares what the top layer leaves over, and so does the
    // event crate's blend.
    let mix = blend(
        &[
            ActiveSnapshot {
                name: "low".to_string(),
                weight: 1.0,
                activated_at: 0,
            },
            ActiveSnapshot {
                name: "top".to_string(),
                weight: 0.25,
                activated_at: 1,
            },
        ],
        &[low, top],
    );
    close(heard, mix.bus_volumes[0].volume_db);
}

#[test]
fn an_audition_is_the_runtime_blend_of_effect_values() {
    let alone = audition(MIXER, &[layer(gains("half", 1, -12.0), 0.5)]).unwrap();
    close(change_on_music(&alone), -6.0);

    let low = gains("low", 1, -12.0);
    let top = gains("top", 2, -3.0);
    let both = audition(MIXER, &[layer(low.clone(), 1.0), layer(top.clone(), 0.25)]).unwrap();
    let heard = change_on_music(&both);
    close(heard, -9.75);
    close(heard, played(MIXER, &[(low, 1.0), (top, 0.25)]));
}

#[test]
fn an_audition_goes_through_the_current_mixer() {
    // The bus the snapshot offsets has its own fader down; the offset is what
    // comes out, and a muted route has nothing to say.
    let faded = "type = \"acacia.audio.audiomixersettings\"\n\n[master]\nvolume_db = 0.0\n\n[[buses]]\nname = \"Music\"\nid = 1\nvolume_db = -20.0\n";
    let changes = audition(faded, &[layer(volumes("low", 1, -6.0), 1.0)]).unwrap();
    close(change_on_music(&changes), -6.0);

    let silent = "type = \"acacia.audio.audiomixersettings\"\n\n\
         [master]\nvolume_db = -200.0\n\n[[buses]]\nname = \"Music\"\nid = 1\n";
    let changes = audition(silent, &[layer(volumes("low", 1, -6.0), 1.0)]).unwrap();
    assert_eq!(audition_text(&changes), "Music: nothing to measure");

    let refused = audition(DRY, &[layer(volumes("low", 1, -6.0), 0.0)]).unwrap_err();
    assert!(
        matches!(refused, MixerDocumentError::InvalidAuditionWeight { .. }),
        "{refused}"
    );
    let refused = audition(DRY, &[layer(volumes("low", 1, -6.0), 1.5)]).unwrap_err();
    assert!(
        matches!(refused, MixerDocumentError::InvalidAuditionWeight { .. }),
        "{refused}"
    );
    let mut empty = volumes("low", 1, -6.0);
    empty.bus_volumes.clear();
    let refused = audition(DRY, &[layer(empty, 1.0)]).unwrap_err();
    assert!(matches!(refused, MixerDocumentError::EmptyAudition), "{refused}");

    // An entry that names an effect the mixer lacks is the runtime's to refuse.
    let refused = audition(DRY, &[layer(gains("lost", 1, -6.0), 1.0)]).unwrap_err();
    assert!(refused.to_string().to_lowercase().contains("effect"), "{refused}");
}

#[test]
fn an_effect_replaced_under_a_snapshot_gets_its_base_back_when_the_snapshot_ends() {
    let game = Game::of(MIXER, vec![0.5; AUDITION * BLOCK]);
    {
        let mut audio = game.audio.borrow_mut();
        // -12.0412 dB is a quarter.
        audio.1.register_snapshot(&gains("duck", 1, -12.0412)).unwrap();
        audio.1.activate_snapshot("duck", AudioFade::IMMEDIATE).unwrap();
        audio.1.update_snapshots().unwrap();
    }
    let level = |game: &Game| *game.render().last().unwrap();
    assert!((level(&game) - 0.125).abs() < 1.0e-3);

    // The rack replaces the effect the snapshot holds: the replacement starts at
    // the snapshot's value, with the file's default as its base.
    let mix = || game.observation().unwrap().snapshot.clone();
    let target = LiveTarget::Bus("Music".to_string());
    let mut rack = LiveRack::default();
    rack.select(&mix(), &target, 0).unwrap();
    rack.remove(&game).unwrap();
    LiveRack::add(&game, &mix(), &target, "Gain").unwrap();
    game.audio.borrow_mut().1.update_snapshots().unwrap();
    assert!((level(&game) - 0.125).abs() < 1.0e-3);

    {
        let mut audio = game.audio.borrow_mut();
        audio.1.deactivate_snapshot("duck", AudioFade::IMMEDIATE).unwrap();
        audio.1.update_snapshots().unwrap();
    }
    assert!((level(&game) - 0.5).abs() < 1.0e-3);
}

/// The page's set button saves the volume typed for the bus typed, against
/// the project's mixer.
#[test]
fn a_click_on_set_volume_saves_the_volume_typed() {
    use acacia_audio_session_editor::catalog::SNAPSHOT_DATA_TYPE;
    use acacia_audio_session_editor::document::{DocumentSession, MIXER_SETTINGS_PATH};

    use crate::editor::{Action, Assets, Editor, act_on, panel};

    const PATH: &str = "assets/audio/duck.acaciadata";
    let assets = Assets::default().with("duck", PATH, DOCUMENT);
    let editor = Editor::over(&assets)
        .with_file(MIXER_SETTINGS_PATH, MIXER)
        .with_panel_window();
    editor.inside(|| {
        let mut document = DocumentSession::open_asset("duck", PATH).unwrap();
        let actions = [
            Action::typed("mixer-snapshot-bus", "Music"),
            Action::typed("mixer-snapshot-volume", "-6"),
            Action::clicked("mixer-snapshot-set-volume"),
        ];
        let mut panel = panel(SNAPSHOT_DATA_TYPE, "acacia-audio.mixer.snapshot");
        act_on(&mut *panel, &mut document, &actions).unwrap();
        assert_eq!(document.diagnostics(), []);
    });
    assert_eq!(read(&assets.text("duck")).bus_volumes, [("Music".to_string(), -6.0)]);
}
