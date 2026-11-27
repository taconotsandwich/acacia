//! The console against a real mixer: what a gesture plays comes out in the
//! PCM, what it writes is one transaction, and the meters read known signals.

use std::cell::{Cell, RefCell};
use std::f32::consts::TAU;
use std::sync::Arc;
use std::time::Instant;

use acacia_app::App;
use acacia_audio::{
    AudioClip, AudioInspection, AudioLiveContext, AudioLiveEdit, AudioMixer, AudioPlugin,
    AudioState, BusId, PlayOptions, SpeakerLayout,
};
use acacia_loader::AssetLoaderPlugin;

use crate::mixer::console::{BusSwitch, Console, MixSource, Strip};
use acacia_audio_session_editor::catalog::load_mixer;
use acacia_audio_session_editor::document::FieldEdit;
use acacia_audio_session_editor::live::LiveObservation;

const MIXER: &str = "type = \"AudioMixerSettings\"\n\n[master]\nvolume_db = 0.0\n\n[[buses]]\nname = \"Music\"\nid = 1\nvca = \"Band\"\nvolume_db = -6.0\n\n[[buses]]\nname = \"Voice\"\nid = 2\n\n[[vcas]]\nname = \"Band\"\nvolume_db = 0.0\n";

/// Frames rendered at a time, and so what one meter reading covers: a whole
/// period of the sine.
pub(super) const BLOCK: usize = 16;
pub(super) const AUDITION: usize = 256;

/// A game: a mixer's file playing, with a clip of `samples` on Music.
pub(super) struct Game {
    pub(super) audio: RefCell<(AudioState, AudioMixer)>,
    // The output the state renders through goes with the app.
    _app: App,
    refuses: Cell<bool>,
    pub(super) sent: Cell<usize>,
}

impl Game {
    fn playing(samples: Vec<f32>) -> Self {
        Self::of(MIXER, samples)
    }

    /// `mixer` playing `samples` on its bus with id 1.
    pub(super) fn of(mixer: &str, samples: Vec<f32>) -> Self {
        let mut config = load_mixer(mixer).unwrap();
        config.mix_layout = Some(SpeakerLayout::mono());
        config.sample_rate = 1_000;
        config.buffer_size = BLOCK as u32;
        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        app.add_resource(config);
        app.add_plugin(AudioPlugin::without_output());
        let state = app.world.remove_resource::<AudioState>().unwrap();
        let mixer = app.world.remove_resource::<AudioMixer>().unwrap();
        let frames = samples.len();
        let clip = AudioClip::buffered(
            samples.into(),
            1_000,
            1,
            frames as u64,
            frames as f64 / 1_000.0,
        );
        let options = PlayOptions {
            bus: BusId(1),
            volume: 1.0,
            looping: true,
            ..Default::default()
        };
        let mut state = state;
        state.play(&clip, &options).unwrap();
        Self {
            audio: RefCell::new((state, mixer)),
            _app: app,
            refuses: Cell::new(false),
            sent: Cell::new(0),
        }
    }

    /// A clip of nothing but `level`.
    fn holding(level: f32) -> Self {
        Self::playing(vec![level; AUDITION * BLOCK])
    }

    /// Render and give back the last block.
    pub(super) fn render(&self) -> Vec<f32> {
        let audio = self.audio.borrow();
        let mut block = Vec::new();
        for _ in 0..AUDITION / BLOCK {
            block = audio.0.render(BLOCK).unwrap();
        }
        block
    }
}

impl MixSource for Game {
    fn update(&self) {}

    fn observation(&self) -> Option<Arc<LiveObservation>> {
        let audio = self.audio.borrow();
        Some(Arc::new(LiveObservation {
            sequence: 0,
            runtime: 0,
            received_at: Instant::now(),
            snapshot: Box::new(AudioInspection::capture(&audio.0, &audio.1, None, None)),
        }))
    }

    fn send(&self, edit: AudioLiveEdit) -> Result<(), String> {
        if self.refuses.get() {
            return Err("too many unanswered".to_string());
        }
        let mut audio = self.audio.borrow_mut();
        let (audio, mixer) = &mut *audio;
        edit.apply(&mut AudioLiveContext {
            audio,
            mixer,
            events: None,
            beat: None,
            input: None,
            processors: None,
            capture: None,
        })
        .map_err(|error| error.to_string())?;
        self.sent.set(self.sent.get() + 1);
        Ok(())
    }

    fn refusal(&self) -> Option<String> {
        None
    }
}

/// A game that is not playing.
pub(super) struct NoGame;

impl MixSource for NoGame {
    fn update(&self) {}
    fn observation(&self) -> Option<Arc<LiveObservation>> {
        None
    }
    fn send(&self, _edit: AudioLiveEdit) -> Result<(), String> {
        panic!("nothing to send to");
    }
    fn refusal(&self) -> Option<String> {
        None
    }
}

fn music() -> Strip {
    Strip::Bus("Music".to_string())
}

fn near(left: &[f32], right: &[f32], tolerance: f32) -> bool {
    left.len() == right.len()
        && left
            .iter()
            .zip(right)
            .all(|(left, right)| (left - right).abs() <= tolerance)
}

#[test]
fn a_cancelled_gesture_puts_back_what_played_and_writes_nothing() {
    let game = Game::holding(0.25);
    let before = game.render();
    let mut console = Console::default();

    console.move_fader(&game, music(), -12.0);
    console.move_fader(&game, music(), -20.0);
    let moved = game.render();
    assert!(
        moved[0].abs() < before[0].abs() * 0.5,
        "{moved:?} against {before:?}"
    );

    console.cancel(&game);
    assert_eq!(console.gesture(), None);
    assert_eq!(console.plan_apply(MIXER).unwrap(), None);
    assert!(near(&game.render(), &before, 1e-5));
}

#[test]
fn an_applied_gesture_is_one_transaction_however_many_moves_it_made() {
    let game = Game::holding(0.25);
    let mut console = Console::default();
    for volume_db in [-3.0, -9.0, -12.0] {
        console.move_fader(&game, music(), volume_db);
    }
    assert_eq!(game.sent.get(), 3);

    let (label, edits) = console.plan_apply(MIXER).unwrap().unwrap();
    assert_eq!(label, "Set Music volume");
    assert_eq!(edits, vec![FieldEdit::set("buses[0].volume_db", "-12")]);

    let held = game.render();
    console.applied();
    assert_eq!(console.gesture(), None);
    assert!(
        near(&game.render(), &held, 1e-5),
        "the game keeps what it plays"
    );
}

#[test]
fn a_vca_gesture_moves_the_vca_and_cancels_like_a_bus() {
    let game = Game::holding(0.25);
    let before = game.render();
    let mut console = Console::default();
    let band = Strip::Vca("Band".to_string());

    console.move_fader(&game, band.clone(), -20.0);
    assert!(game.render()[0].abs() < before[0].abs() * 0.5);
    let (_, edits) = console.plan_apply(MIXER).unwrap().unwrap();
    assert_eq!(edits, vec![FieldEdit::set("vcas[0].volume_db", "-20")]);

    console.cancel(&game);
    assert!(near(&game.render(), &before, 1e-5));
}

#[test]
fn another_strip_closes_the_open_gesture_the_way_a_cancel_does() {
    let game = Game::holding(0.25);
    let before = game.render();
    let mut console = Console::default();

    console.move_fader(&game, music(), -30.0);
    console.move_fader(&game, Strip::Bus("Voice".to_string()), -6.0);

    assert_eq!(
        console.gesture().map(|gesture| gesture.strip.clone()),
        Some(Strip::Bus("Voice".to_string()))
    );
    assert!(
        near(&game.render(), &before, 1e-5),
        "Music is back where it was, and nothing plays on Voice"
    );
}

#[test]
fn with_no_game_a_gesture_still_applies_and_a_switch_says_why_it_cannot() {
    let mut console = Console::default();
    console.move_fader(&NoGame, music(), -3.0);
    assert!(console.status(None).contains("Music at -3.0 dB"));
    let (_, edits) = console.plan_apply(MIXER).unwrap().unwrap();
    assert_eq!(edits, vec![FieldEdit::set("buses[0].volume_db", "-3")]);
    console.cancel(&NoGame);

    let refused = console
        .send_switch(&NoGame, "Music", BusSwitch::Mute)
        .unwrap_err();
    assert!(refused.contains("No game is playing"), "{refused}");
}

#[test]
fn an_edit_the_connection_will_not_take_waits_for_the_next_frame() {
    let game = Game::holding(0.25);
    let before = game.render();
    let mut console = Console::default();
    console.move_fader(&game, music(), -30.0);
    let moved = game.render();

    game.refuses.set(true);
    console.cancel(&game);
    assert!(console.owes());
    assert!(console.status(None).contains("too many unanswered"));
    assert!(near(&game.render(), &moved, 1e-5));

    game.refuses.set(false);
    console.flush(&game);
    assert!(!console.owes());
    assert_eq!(console.status(None), "");
    assert!(near(&game.render(), &before, 1e-5));
}

#[test]
fn the_meters_read_what_a_known_signal_measures() {
    // A sine of amplitude a peaks at a and measures a / sqrt(2): -6.0 and -9.0 dB
    // for a half, with the bus's own fader in the way at -6.0 dB. A whole number
    // of periods in a block, so that one block is a fair measurement.
    let sine = (0..AUDITION * BLOCK)
        .map(|frame| (TAU * frame as f32 / BLOCK as f32).sin())
        .collect::<Vec<_>>();
    let game = Game::playing(sine);
    game.render();
    let mut console = Console::default();
    let seen = game.observation().unwrap();
    let meters = console.meters(&seen.snapshot);
    let line = meters
        .lines()
        .find(|line| line.starts_with("Music:"))
        .unwrap();
    assert_eq!(line, "Music: peak -6.0 dB rms -9.0 dB fader -6.0 dB");
    assert!(
        meters.contains("Voice: peak -inf dB rms -inf dB fader 0.0 dB"),
        "{meters}"
    );
    assert!(meters.contains("VCA Band: fader 0.0 dB"), "{meters}");
}

#[test]
fn a_clip_stays_marked_until_it_is_cleared() {
    let game = Game::holding(2.0);
    game.render();
    let mut console = Console::default();
    let seen = game.observation().unwrap();
    let meters = console.meters(&seen.snapshot);
    let line = meters
        .lines()
        .find(|line| line.starts_with("Music:"))
        .unwrap();
    assert_eq!(line, "Music: peak 0.0 dB rms 0.0 dB fader -6.0 dB CLIP");

    let quiet = Game::holding(0.25);
    quiet.render();
    let seen = quiet.observation().unwrap();
    assert!(console.meters(&seen.snapshot).contains("CLIP"));
    console.clear_clips();
    assert!(!console.meters(&seen.snapshot).contains("CLIP"));
}

#[test]
fn a_switch_flips_what_the_game_has() {
    let game = Game::holding(0.25);
    let mut console = Console::default();
    console
        .send_switch(&game, "Music", BusSwitch::Mute)
        .unwrap();
    console
        .send_switch(&game, "Music", BusSwitch::Solo)
        .unwrap();
    console
        .send_switch(&game, "Voice", BusSwitch::Pause)
        .unwrap();
    let seen = game.observation().unwrap();
    let meters = console.meters(&seen.snapshot);
    assert!(meters.contains("fader -6.0 dB muted soloed"), "{meters}");
    assert!(meters.contains("fader 0.0 dB paused"), "{meters}");

    console
        .send_switch(&game, "Music", BusSwitch::Mute)
        .unwrap();
    let seen = game.observation().unwrap();
    assert!(!console.meters(&seen.snapshot).contains("muted"));
    let refused = console
        .send_switch(&game, "Nowhere", BusSwitch::Mute)
        .unwrap_err();
    assert!(refused.contains("no bus 'Nowhere'"), "{refused}");
}
