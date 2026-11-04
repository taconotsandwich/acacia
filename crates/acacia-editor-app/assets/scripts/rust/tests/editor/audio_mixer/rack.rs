//! The rack pages: a chain's order is the file's and plays in the PCM, one edit
//! is one undo step, a handle the game has replaced is refused, and what this
//! editor does not know stays on disk.

use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use acacia_audio_editor::audio::processor::{AudioProcessorId, AudioProcessorKind};
use acacia_audio_editor::audio::{
    AudioClip, AudioInspection, AudioLiveEdit, AudioMixer, AudioPlugin, AudioProcessorInspection,
    AudioProcessorsInspection, AudioState, DspEffectConfig, DspParam, PlayOptions, SpeakerLayout,
};
use acacia_audio_editor::live::LiveObservation;
use acacia_audio_editor::mixer::{MixSource, load_mixer, set_mix_source};

use super::console::{hide_window, run_frames};
use super::{
    DIAGNOSTICS, MIXER_PATH, MIXER_WINDOW, REDO, UNDO, click, disk, show_panel, type_into,
};
use crate::audio_documents::{AUDIO_WINDOW, Documents, EVENT_PATH};
use crate::{managed_session_turn, run_until_idle};

const CHAIN: &str = "mixer-rack-chain";
const DESCRIPTORS: &str = "mixer-rack-descriptors";
const KINDS: &str = "mixer-rack-kinds";
const BUS: &str = "mixer-rack-bus";
const INDEX: &str = "mixer-rack-index";
const KIND: &str = "mixer-rack-kind";
const TO: &str = "mixer-rack-to";
const PARAMETER: &str = "mixer-rack-parameter";
const VALUE: &str = "mixer-rack-value";
const ADD: &str = "mixer-rack-add";
const REMOVE: &str = "mixer-rack-remove";
const MOVE: &str = "mixer-rack-move";
const SET: &str = "mixer-rack-set";

const LIVE_CHAIN: &str = "mixer-rack-live-chain";
const LIVE_TARGET: &str = "mixer-rack-live-target";
const LIVE_INDEX: &str = "mixer-rack-live-index";
const LIVE_PARAMETER: &str = "mixer-rack-live-parameter";
const LIVE_VALUE: &str = "mixer-rack-live-value";
const LIVE_SELECT: &str = "mixer-rack-live-select";
const LIVE_BYPASS: &str = "mixer-rack-live-bypass";
const LIVE_SET: &str = "mixer-rack-live-set";
const PROCESSORS: &str = "mixer-rack-processors";

const VOICE_CHAIN: &str = "mixer-voice-rack-chain";

const BARE: &str = "type = \"AudioMixerSettings\"\n\n[master]\nvolume_db = 0.0\n\n[[buses]]\nname = \"Music\"\nid = 1\n";

/// The rack page on a project whose mixer holds `text`.
fn rack_page(text: &'static str) -> Documents {
    let write = move |session: &mut acacia_editor::session::EditorSession| {
        let path = std::path::Path::new(session.project_path()).join(MIXER_PATH);
        std::fs::write(path, text).unwrap();
    };
    let mut editor = Documents::package_window(MIXER_WINDOW, write);
    show_panel(&mut editor, CHAIN);
    editor
}

fn add(editor: &mut Documents, kind: &str) {
    type_into(editor, KIND, kind);
    click(editor, ADD);
    let shown = format!(": {kind}");
    editor.settle(&format!("{kind} shows"), |editor| {
        editor.shown(CHAIN).contains(&shown)
    });
}

fn set(editor: &mut Documents, index: &str, parameter: &str, value: &str) {
    type_into(editor, INDEX, index);
    type_into(editor, PARAMETER, parameter);
    type_into(editor, VALUE, value);
    click(editor, SET);
    let shown = format!("{parameter} = ");
    editor.settle(&format!("{parameter} shows"), |editor| {
        editor.shown(CHAIN).contains(&shown)
    });
}

/// The sample 0.5 settles on through the mixer `text` holds, on Music.
fn rendered(text: &str) -> f32 {
    const FRAMES: usize = 4_096;
    let mut config = load_mixer(text).unwrap();
    config.mix_layout = Some(SpeakerLayout::mono());
    config.sample_rate = 1_000;
    config.buffer_size = 16;
    let mut app = acacia_app::App::new();
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_resource(config);
    app.add_plugin(AudioPlugin::without_output());
    let bus = app
        .world
        .resource::<AudioMixer>()
        .find_bus("Music")
        .unwrap();
    let samples: Arc<[f32]> = vec![0.5; FRAMES].into();
    let clip = AudioClip::buffered(samples, 1_000, 1, FRAMES as u64, FRAMES as f64 / 1_000.0);
    let state = app.world.resource_mut::<AudioState>();
    state
        .play(
            &clip,
            &PlayOptions {
                bus,
                volume: 1.0,
                ..Default::default()
            },
        )
        .unwrap();
    *state.render(512).unwrap().last().unwrap()
}

#[track_caller]
fn assert_close(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < 0.001,
        "{actual} is not {expected}"
    );
}

#[test]
fn a_chain_plays_in_its_order_saves_reopens_and_one_undo_takes_each_edit_back() {
    let _turn = managed_session_turn();
    let mut editor = rack_page(BARE);
    editor.settle("every effect is on offer", |editor| {
        editor.shown(KINDS).contains("Harmonizer")
    });
    type_into(&mut editor, BUS, "Music");
    editor.settle("Music holds nothing yet", |editor| {
        editor.shown(CHAIN) == "No effects."
    });

    add(&mut editor, "Gain");
    let gain_alone = disk(&editor, MIXER_PATH);
    assert!(gain_alone.contains("type = \"Gain\""), "{gain_alone}");
    click(&mut editor, UNDO);
    editor.settle("undo takes the first effect back", |editor| {
        editor.shown(CHAIN) == "No effects."
    });
    assert_eq!(disk(&editor, MIXER_PATH), BARE, "the list goes with it");
    click(&mut editor, REDO);
    editor.settle("redo gives it again", |editor| {
        editor.shown(CHAIN).contains("0: Gain")
    });

    // 0.5 at a quarter crushes to nothing, and crushed first it stays to land on
    // a quarter of it.
    set(&mut editor, "0", "gain_db", "-12.0412");
    add(&mut editor, "Bitcrusher");
    set(&mut editor, "1", "bits", "2");
    editor.settle(
        "the page shows the controls of the effect typed",
        |editor| editor.shown(DESCRIPTORS).contains("bits: 1 to 24"),
    );
    let gain_first = disk(&editor, MIXER_PATH);
    assert_close(rendered(&gain_first), 0.0);

    type_into(&mut editor, INDEX, "0");
    type_into(&mut editor, TO, "1");
    click(&mut editor, MOVE);
    editor.settle("the chain shows its new order", |editor| {
        editor.shown(CHAIN).starts_with("0: Bitcrusher")
    });
    let crush_first = disk(&editor, MIXER_PATH);
    assert_close(rendered(&crush_first), 0.125);

    click(&mut editor, UNDO);
    editor.settle("undo takes the move back", |editor| {
        editor.shown(CHAIN).starts_with("0: Gain")
    });
    assert_eq!(disk(&editor, MIXER_PATH), gain_first);
    click(&mut editor, REDO);
    editor.settle("redo moves it again", |editor| {
        editor.shown(CHAIN).starts_with("0: Bitcrusher")
    });
    assert_eq!(disk(&editor, MIXER_PATH), crush_first);

    type_into(&mut editor, INDEX, "0");
    click(&mut editor, REMOVE);
    editor.settle("the effect goes", |editor| {
        !editor.shown(CHAIN).contains("Bitcrusher")
    });
    assert_close(rendered(&disk(&editor, MIXER_PATH)), 0.125);
    click(&mut editor, UNDO);
    editor.settle("undo puts it back", |editor| {
        editor.shown(CHAIN).contains("Bitcrusher")
    });
    assert_eq!(disk(&editor, MIXER_PATH), crush_first);

    type_into(&mut editor, INDEX, "0");
    type_into(&mut editor, PARAMETER, "bits");
    type_into(&mut editor, VALUE, "99");
    click(&mut editor, SET);
    editor.settle("a value out of range is refused", |editor| {
        editor.shown(DIAGNOSTICS).contains("runs from 1 to 24")
    });
    assert_eq!(disk(&editor, MIXER_PATH), crush_first);
    editor.stop();

    let saved: &'static str = Box::leak(crush_first.into_boxed_str());
    let mut reopened = rack_page(saved);
    type_into(&mut reopened, BUS, "Music");
    reopened.settle("the chain reads back", |editor| {
        editor.shown(CHAIN).starts_with("0: Bitcrusher")
    });
    assert!(reopened.shown(CHAIN).contains("1: Gain"));
    reopened.stop();
}

#[test]
fn a_master_chain_writes_each_band_where_the_runtime_reads_it() {
    let _turn = managed_session_turn();
    let mut editor = rack_page(BARE);

    type_into(&mut editor, KIND, "MultibandDynamics");
    editor.settle("the fourth band is on offer", |editor| {
        editor.shown(DESCRIPTORS).contains("top_crossover_hz")
    });
    click(&mut editor, ADD);
    editor.settle("the effect shows", |editor| {
        editor.shown(CHAIN).contains("0: MultibandDynamics")
    });
    let bare_effect = disk(&editor, MIXER_PATH);

    type_into(&mut editor, INDEX, "0");
    type_into(&mut editor, PARAMETER, "low_attack_ms");
    type_into(&mut editor, VALUE, "5");
    click(&mut editor, SET);
    editor.settle("the first band is written", |editor| {
        editor.shown(CHAIN).contains("bands = ")
    });
    let low = disk(&editor, MIXER_PATH);
    type_into(&mut editor, PARAMETER, "top_attack_ms");
    type_into(&mut editor, VALUE, "7");
    click(&mut editor, SET);
    editor.settle("the top band is written", |editor| {
        editor.shown(CHAIN).contains("top_band = ")
    });

    let written = disk(&editor, MIXER_PATH);
    let config = load_mixer(&written).unwrap_or_else(|error| panic!("{error}: {written}"));
    let DspEffectConfig::MultibandDynamics {
        bands, top_band, ..
    } = &config.master.effects[0]
    else {
        panic!("{:?}", config.master.effects);
    };
    assert_eq!(bands[0].attack_ms, 5.0);
    assert_eq!(top_band.as_ref().unwrap().attack_ms, 7.0);

    type_into(&mut editor, PARAMETER, "top_mix");
    type_into(&mut editor, VALUE, "1");
    click(&mut editor, SET);
    editor.settle("a live control has no key", |editor| {
        editor.shown(DIAGNOSTICS).contains("live control")
    });
    assert_eq!(disk(&editor, MIXER_PATH), written);

    click(&mut editor, UNDO);
    editor.settle("one undo takes the top band", |editor| {
        !editor.shown(CHAIN).contains("top_band")
    });
    assert_eq!(disk(&editor, MIXER_PATH), low);
    click(&mut editor, UNDO);
    editor.settle("one undo takes the bands it made", |editor| {
        !editor.shown(CHAIN).contains("bands")
    });
    assert_eq!(disk(&editor, MIXER_PATH), bare_effect);
    editor.stop();
}

#[test]
fn what_the_editor_does_not_know_is_shown_refused_and_stays_on_disk() {
    const WRITTEN: &str = "type = \"AudioMixerSettings\"\n\n[master]\nvolume_db = 0.0\n\n[[buses]]\nname = \"Music\"\nid = 1\n\n[[buses.effects]]\ntype = \"Gain\"\nfuture_knob = 3\n\n[[buses.effects]]\ntype = \"FutureVerb\"\nsize = 9.0\n";
    let _turn = managed_session_turn();
    let mut editor = rack_page(WRITTEN);
    type_into(&mut editor, BUS, "Music");
    editor.settle("the page names what it keeps", |editor| {
        let shown = editor.shown(CHAIN);
        shown.contains("kept as written: future_knob = 3")
            && shown.contains("1: FutureVerb, not known to this editor, kept as written: size")
    });

    type_into(&mut editor, INDEX, "1");
    type_into(&mut editor, PARAMETER, "size");
    type_into(&mut editor, VALUE, "1");
    click(&mut editor, SET);
    editor.settle("the unknown effect is refused", |editor| {
        editor
            .shown(DIAGNOSTICS)
            .contains("Its values stay as written")
    });
    assert_eq!(disk(&editor, MIXER_PATH), WRITTEN);

    set(&mut editor, "0", "gain_db", "-6");
    let edited = disk(&editor, MIXER_PATH);
    assert!(edited.contains("gain_db = -6"), "{edited}");
    assert!(edited.contains("future_knob = 3"), "{edited}");
    assert!(edited.contains("type = \"FutureVerb\""), "{edited}");
    assert!(edited.contains("size = 9.0"), "{edited}");

    type_into(&mut editor, TO, "1");
    click(&mut editor, MOVE);
    editor.settle("the unknown effect moves whole", |editor| {
        editor.shown(CHAIN).starts_with("0: FutureVerb")
    });
    let moved = disk(&editor, MIXER_PATH);
    assert!(
        moved.contains("size = 9.0") && moved.contains("future_knob = 3"),
        "{moved}"
    );

    click(&mut editor, UNDO);
    click(&mut editor, UNDO);
    editor.settle("undo gives the file back", |editor| {
        !editor.shown(CHAIN).contains("gain_db")
    });
    assert_eq!(disk(&editor, MIXER_PATH), WRITTEN);
    editor.stop();
}

/// A game seen only through its source. It refuses an edit to a handle it no
/// longer has, as the real one does.
struct Game {
    mix: Mutex<AudioInspection>,
    sent: Mutex<Vec<AudioLiveEdit>>,
    updates: AtomicU64,
}

const PLAYING: &str = "type = \"AudioMixerSettings\"\n\n[master]\nvolume_db = 0.0\n\n[[buses]]\nname = \"Music\"\nid = 1\n\n[[buses.effects]]\ntype = \"Gain\"\ngain_db = -3.0\n";

impl Game {
    fn of(text: &str) -> Arc<Self> {
        let config = load_mixer(text).unwrap();
        let mut app = acacia_app::App::new();
        app.add_plugin(acacia_loader::AssetLoaderPlugin);
        app.add_resource(config);
        app.add_plugin(AudioPlugin::without_output());
        let mix = {
            let state = app.world.resource::<AudioState>();
            let mixer = app.world.resource::<AudioMixer>();
            AudioInspection::capture(&state, &mixer, None, None)
        };
        Arc::new(Self {
            mix: Mutex::new(mix),
            sent: Mutex::default(),
            updates: AtomicU64::new(0),
        })
    }

    /// What a game does when it replaces its effect: the slot's next generation.
    fn replace_effect(&self) {
        let mut mix = self.mix.lock().unwrap();
        let bus = mix
            .buses
            .iter_mut()
            .find(|bus| bus.path == "Music")
            .unwrap();
        bus.effects[0].handle.generation += 1;
    }

    fn register(&self, processors: AudioProcessorsInspection) {
        self.mix.lock().unwrap().processors = Some(processors);
    }

    fn sent(&self) -> usize {
        self.sent.lock().unwrap().len()
    }
}

struct Source(Arc<Game>);

impl MixSource for Source {
    fn update(&self) {
        self.0.updates.fetch_add(1, Ordering::Relaxed);
    }

    fn observation(&self) -> Option<Arc<LiveObservation>> {
        Some(Arc::new(LiveObservation {
            sequence: 0,
            runtime: 0,
            received_at: Instant::now(),
            snapshot: Box::new(self.0.mix.lock().unwrap().clone()),
        }))
    }

    fn send(&self, edit: AudioLiveEdit) -> Result<(), String> {
        let effect = match &edit {
            AudioLiveEdit::EffectParameter { effect, .. }
            | AudioLiveEdit::EffectBypass { effect, .. }
            | AudioLiveEdit::EffectMove { effect, .. }
            | AudioLiveEdit::EffectRemove { effect } => Some(*effect),
            _ => None,
        };
        let known = effect.is_none_or(|effect| {
            let mix = self.0.mix.lock().unwrap();
            let bus = mix.buses.iter().find(|bus| bus.path == "Music").unwrap();
            bus.effects.iter().any(|playing| playing.handle == effect)
        });
        if !known {
            return Err("that effect handle is stale".to_string());
        }
        self.0.sent.lock().unwrap().push(edit);
        Ok(())
    }

    fn refusal(&self) -> Option<String> {
        None
    }
}

fn game_on(game: &Arc<Game>, editor: &mut Documents) {
    let source = game.clone();
    editor
        .thread
        .handle()
        .with_services(move |_| set_mix_source(Rc::new(Source(source))))
        .unwrap();
}

fn registered(name: &str, fault_count: u64) -> AudioProcessorsInspection {
    AudioProcessorsInspection {
        factories: vec![AudioProcessorInspection {
            id: AudioProcessorId(1),
            name: name.to_string(),
            kind: AudioProcessorKind::Dsp,
            live_instances: 2,
            fault_count,
            parameters: vec![DspParam::new("time", 0.0, 2.0, 1.0)],
        }],
        plugins: Vec::new(),
    }
}

#[test]
fn a_replaced_effect_refuses_the_old_handle_until_it_is_selected_again() {
    let _turn = managed_session_turn();
    let mut editor = rack_page(PLAYING);
    let game = Game::of(PLAYING);
    game.register(registered("com.acme.echo", 3));
    game_on(&game, &mut editor);
    editor.settle("the page shows what the game has", |editor| {
        editor
            .shown(PROCESSORS)
            .contains("com.acme.echo: available, Dsp, live 2, faults 3")
    });

    type_into(&mut editor, LIVE_TARGET, "Music");
    editor.settle("the page reads the chain", |editor| {
        editor.shown(LIVE_CHAIN).contains("0: Gain")
    });
    type_into(&mut editor, LIVE_INDEX, "0");
    click(&mut editor, LIVE_SELECT);
    editor.settle("the selection shows", |editor| {
        editor.shown(LIVE_CHAIN).contains("> 0: Gain")
    });
    click(&mut editor, LIVE_BYPASS);
    assert_eq!(game.sent(), 1, "the held handle reaches the game");

    game.replace_effect();
    editor.settle("the selection no longer marks what replaced it", |editor| {
        !editor.shown(LIVE_CHAIN).contains('>')
    });
    click(&mut editor, LIVE_BYPASS);
    editor.settle("the game's refusal shows", |editor| {
        editor.shown(DIAGNOSTICS).contains("stale")
    });
    assert_eq!(game.sent(), 1);
    type_into(&mut editor, LIVE_PARAMETER, "gain_db");
    type_into(&mut editor, LIVE_VALUE, "0");
    click(&mut editor, LIVE_SET);
    editor.settle("the page refuses a value for it", |editor| {
        editor.shown(DIAGNOSTICS).contains("no longer plays")
    });
    assert_eq!(game.sent(), 1);

    click(&mut editor, LIVE_SELECT);
    editor.settle("selecting again holds the new one", |editor| {
        editor.shown(LIVE_CHAIN).contains("> 0: Gain")
    });
    click(&mut editor, LIVE_SET);
    assert_eq!(game.sent(), 2);
    assert_eq!(disk(&editor, MIXER_PATH), PLAYING, "none of it was written");
    editor.stop();
}

#[test]
fn a_rack_off_show_reads_nothing_and_holds_no_selection() {
    let _turn = managed_session_turn();
    let mut editor = rack_page(PLAYING);
    let game = Game::of(PLAYING);
    game_on(&game, &mut editor);
    type_into(&mut editor, LIVE_TARGET, "Music");
    type_into(&mut editor, LIVE_INDEX, "0");
    click(&mut editor, LIVE_SELECT);
    editor.settle("the selection shows", |editor| {
        editor.shown(LIVE_CHAIN).contains("> 0: Gain")
    });
    let before = game.updates.load(Ordering::Relaxed);
    editor.settle("the page on show keeps reading", |_| {
        game.updates.load(Ordering::Relaxed) > before
    });

    hide_window(&mut editor);
    run_frames(&mut editor);
    let resting = game.updates.load(Ordering::Relaxed);
    run_frames(&mut editor);
    assert_eq!(game.updates.load(Ordering::Relaxed), resting);

    editor
        .thread
        .handle()
        .with_services(|services| {
            assert!(services.dock().borrow_mut().select_panel(MIXER_WINDOW));
            services.sync_extension_windows();
        })
        .unwrap();
    editor.settle("the page reads again", |_| {
        game.updates.load(Ordering::Relaxed) > resting
    });
    editor.settle("it holds nothing of the game from before", |editor| {
        let shown = editor.shown(LIVE_CHAIN);
        shown.contains("0: Gain") && !shown.contains('>')
    });
    editor.stop();
}

const VOICE_EVENT: &str = "type = \"acacia.audio.audioevent\"\nname = \"footstep\"\nbus = \"Master\"\npriority = 128\nmax_instances = 4\nstealing = \"none\"\n\n[instrument]\ntype = \"single\"\nclip = \"project://assets/step.wav\"\n\n[[effects]]\nbypass = true\nfuture_knob = 3\nparameters = [[4, { Float = 0.25 }]]\n\n[effects.effect]\nprocessor = \"com.none.echo\"\n";

/// The event's voice chain, on a game that has `com.acme.echo`.
fn voice_page(game: &Arc<Game>) -> Documents {
    let write = |session: &mut acacia_editor::session::EditorSession| {
        let path = std::path::Path::new(session.project_path()).join(EVENT_PATH);
        std::fs::write(path, VOICE_EVENT).unwrap();
    };
    let mut editor = Documents::package_window(AUDIO_WINDOW, write);
    game_on(game, &mut editor);
    let opened = editor
        .thread
        .handle()
        .with_services(|services| {
            let asset = services
                .session()
                .borrow()
                .snapshot()
                .assets
                .iter()
                .find(|asset| asset.path == EVENT_PATH)
                .cloned()
                .ok_or_else(|| format!("no asset at {EVENT_PATH}"))?;
            services.open_asset_in_extension_window(&asset)
        })
        .unwrap();
    assert_eq!(opened, Ok(true));
    run_until_idle(&mut editor.app);
    show_panel(&mut editor, VOICE_CHAIN);
    editor
}

#[test]
fn a_missing_processor_is_shown_and_its_values_stay_on_disk() {
    let _turn = managed_session_turn();
    let game = Game::of(PLAYING);
    game.register(registered("com.acme.echo", 1));
    let mut editor = voice_page(&game);
    editor.settle("the page names what is missing", |editor| {
        let shown = editor.shown(VOICE_CHAIN);
        shown.contains("com.none.echo [missing:")
            && shown.contains(", bypassed")
            && shown.contains("kept as written: future_knob = 3")
    });

    type_into(&mut editor, "mixer-voice-rack-index", "0");
    type_into(&mut editor, "mixer-voice-rack-parameter", "time");
    type_into(&mut editor, "mixer-voice-rack-value", "0.5");
    click(&mut editor, "mixer-voice-rack-set");
    editor.settle("its parameters are unknown", |editor| {
        editor
            .shown(DIAGNOSTICS)
            .contains("Its values stay as written")
    });
    assert_eq!(disk(&editor, EVENT_PATH), VOICE_EVENT);

    type_into(&mut editor, "mixer-voice-rack-kind", "Gain");
    editor.settle("the page offers its controls", |editor| {
        editor
            .shown("mixer-voice-rack-descriptors")
            .contains("gain_db")
    });
    click(&mut editor, "mixer-voice-rack-add");
    editor.settle("the effect joins the chain", |editor| {
        editor.shown(VOICE_CHAIN).contains("1: Gain")
    });
    type_into(&mut editor, "mixer-voice-rack-processor", "com.acme.echo");
    click(&mut editor, "mixer-voice-rack-add-registered");
    editor.settle("the registered processor is available", |editor| {
        editor
            .shown(VOICE_CHAIN)
            .contains("2: com.acme.echo [available, live 2, faults 1]")
    });
    type_into(&mut editor, "mixer-voice-rack-index", "2");
    click(&mut editor, "mixer-voice-rack-set");
    editor.settle("its parameter is written by its index", |editor| {
        editor
            .shown(VOICE_CHAIN)
            .contains("parameters = [[0, { Float = 0.5 }]]")
    });

    let written: toml_edit::DocumentMut = disk(&editor, EVENT_PATH).parse().unwrap();
    let kept = &written["effects"][0];
    assert_eq!(kept["future_knob"].as_integer(), Some(3));
    assert_eq!(kept["bypass"].as_bool(), Some(true));
    assert_eq!(kept["effect"]["processor"].as_str(), Some("com.none.echo"));
    assert_eq!(kept["parameters"][0][0].as_integer(), Some(4));
    assert_eq!(written["name"].as_str(), Some("footstep"));

    click(&mut editor, UNDO);
    editor.settle("one undo takes the parameter", |editor| {
        !editor.shown(VOICE_CHAIN).contains("parameters = [[0")
    });
    click(&mut editor, UNDO);
    editor.settle("one undo takes the processor", |editor| {
        !editor.shown(VOICE_CHAIN).contains("com.acme.echo")
    });
    click(&mut editor, UNDO);
    editor.settle("one undo takes the effect", |editor| {
        !editor.shown(VOICE_CHAIN).contains("1: Gain")
    });
    assert_eq!(disk(&editor, EVENT_PATH), VOICE_EVENT);
    editor.stop();
}
