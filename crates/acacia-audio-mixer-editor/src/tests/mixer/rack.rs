//! Racks: each descriptor reaches the runtime's config, a chain edit is planned
//! against the file as written, and a live rack's order and handles hold up in
//! the PCM of a real mixer.

use acacia_audio::engine::RawId as _;
use acacia_audio::{
    AudioEffectConfig, AudioEffectKind, AudioEffectParameterInfo, AudioEffectParameterShape, AudioEffectParameterValue,
    AudioEventDefinition, AudioInspection, AudioProcessorInspection, AudioProcessorsInspection,
};
use acacia_audio_mixer::{processor::registry::AudioProcessorId, processor::registry::AudioProcessorKind};

use super::console::Game;
use crate::mixer::console::MixSource;
use crate::mixer::live_rack::{LiveRack, LiveTarget, live_chain_text, processors_text};
use crate::mixer::rack::{
    ParamPlace, bus_chain, descriptors_text, effect_kinds, kinds_text, param_place, parameter_value, plan_add_effect,
    plan_move_effect, plan_remove_effect, plan_set_parameter,
};
use crate::mixer::voice_rack::{
    voice_add_builtin, voice_add_registered, voice_chain_text, voice_move, voice_remove, voice_set_bypass,
    voice_set_parameter,
};
use crate::mixer::{LiveMixError, MixerDocumentError, MixerPlanError};
use acacia_audio_session_editor::document::FieldEdit;

/// `Gain` by a quarter then a two-bit `Bitcrusher` on Music: 0.5 becomes 0.125,
/// which crushes to nothing. The other way round 0.5 survives the crush, then
/// lands on 0.125, so the order is audible in one sample.
const CHAIN: &str = "type = \"acacia.audio.audiomixersettings\"\n\n[master]\nvolume_db = 0.0\n\n[[buses]]\nname = \"Music\"\nid = 1\n\n[[buses.effects]]\ntype = \"Gain\"\ngain_db = -12.0412\n\n[[buses.effects]]\ntype = \"Bitcrusher\"\nbits = 2.0\ndownsample = 1.0\nmix = 1.0\n";

const LEVEL: f32 = 0.5;
const FRAMES: usize = 4_096;

fn music() -> LiveTarget {
    LiveTarget::Bus("Music".to_string())
}

fn mix(game: &Game) -> Box<AudioInspection> {
    game.observation().unwrap().snapshot.clone()
}

/// The sample `game` settles on.
fn settled(game: &Game) -> f32 {
    *game.render().last().unwrap()
}

#[track_caller]
fn assert_plays(game: &Game, expected: f32) {
    let played = settled(game);
    assert!((played - expected).abs() < 1e-3, "played {played}, expected {expected}");
}

/// A value inside `param`, which is not its default.
fn inside(param: &AudioEffectParameterInfo) -> f64 {
    match param.shape {
        AudioEffectParameterShape::Float { min, max, .. } => f64::from(min) + f64::from(max - min) * 0.375,
        ref other => panic!("{} is {other:?}", param.name),
    }
}

/// The config `kind` makes of `name = value`, written where its place says.
fn config_with(kind: AudioEffectKind, name: &str, value: f64) -> Option<toml::Table> {
    let mut effect = toml::Table::new();
    effect.insert(
        "type".to_string(),
        acacia_audio_effects::engine::effect_name(kind).into(),
    );
    match param_place(kind, name) {
        ParamPlace::Key(key) => {
            effect.insert(key, value.into());
        }
        ParamPlace::Band(band, key) => {
            let mut bands = vec![toml::Value::Table(toml::Table::new()); 3];
            bands[band].as_table_mut().unwrap().insert(key, value.into());
            effect.insert("bands".to_string(), toml::Value::Array(bands));
        }
        ParamPlace::TopBand(key) => {
            let mut band = toml::Table::new();
            band.insert(key, value.into());
            effect.insert("top_band".to_string(), toml::Value::Table(band));
        }
        ParamPlace::NotStored => return None,
    }
    Some(effect)
}

/// The value at `name`'s place in an effect's table.
fn read_back(kind: AudioEffectKind, name: &str, effect: &toml::Table) -> Option<toml::Value> {
    match param_place(kind, name) {
        ParamPlace::Key(key) => effect.get(&key).cloned(),
        ParamPlace::Band(band, key) => effect.get("bands")?.get(band)?.get(&key).cloned(),
        ParamPlace::TopBand(key) => effect.get("top_band")?.get(&key).cloned(),
        ParamPlace::NotStored => None,
    }
}

#[test]
fn every_descriptor_a_rack_writes_reaches_the_runtime_config() {
    let mut written = 0;
    for kind in effect_kinds() {
        if kind == AudioEffectKind::ConvolutionReverb {
            continue;
        }
        for param in acacia_audio_effects::engine::effect_params(kind) {
            let value = inside(param);
            let Some(effect) = config_with(kind, &param.name, value) else {
                continue;
            };
            let config: AudioEffectConfig = toml::Value::Table(effect).try_into().unwrap_or_else(|error| {
                panic!(
                    "{} {}: {error}",
                    acacia_audio_effects::engine::effect_name(kind),
                    param.name
                )
            });
            assert_eq!(config.kind(), kind);
            let table = toml::Table::try_from(&config).unwrap();
            let kept = read_back(kind, &param.name, &table).unwrap_or_else(|| {
                panic!(
                    "{} {} is gone: {table}",
                    acacia_audio_effects::engine::effect_name(kind),
                    param.name
                )
            });
            let kept = kept.as_float().unwrap();
            assert!(
                (kept - value).abs() < 1e-2,
                "{} {} kept {kept}, wrote {value}",
                acacia_audio_effects::engine::effect_name(kind),
                param.name
            );
            written += 1;
        }
    }
    assert!(written > 100, "only {written} descriptors were written");
}

#[test]
fn the_page_offers_the_new_bands_and_the_harmonizer() {
    assert!(!kinds_text().contains("Custom"));
    assert!(kinds_text().contains("Harmonizer"));
    let eq = descriptors_text(AudioEffectKind::Eq);
    assert!(eq.contains("sub_gain_db: -24 to 24"), "{eq}");
    assert!(eq.contains("air_frequency"), "{eq}");
    let multiband = descriptors_text(AudioEffectKind::MultibandDynamics);
    assert!(multiband.contains("top_crossover_hz"), "{multiband}");
    assert!(
        multiband.contains("top_mix: 0 to 1, default 0 (live only)"),
        "{multiband}"
    );
    let harmonizer = descriptors_text(AudioEffectKind::Harmonizer);
    assert!(harmonizer.contains("voice_"), "{harmonizer}");
}

#[test]
fn a_chain_edit_is_planned_against_the_file_as_written() {
    let bare = "type = \"acacia.audio.audiomixersettings\"\n\n\
                [master]\nvolume_db = 0.0\n\n[[buses]]\nname = \"Music\"\nid = 1\n";
    assert_eq!(
        plan_add_effect(bare, "Music", "Gain", "").unwrap(),
        vec![
            FieldEdit::set("buses[0].effects", "[]"),
            FieldEdit::Add {
                path: "buses[0].effects".to_string()
            },
            FieldEdit::set("buses[0].effects[0].type", "Gain"),
        ]
    );
    assert_eq!(
        plan_add_effect(bare, "Master", "Gain", "").unwrap()[0],
        FieldEdit::set("master.effects", "[]")
    );
    assert_eq!(
        plan_add_effect(CHAIN, "Music", "Pan", "").unwrap(),
        vec![
            FieldEdit::Add {
                path: "buses[0].effects".to_string()
            },
            FieldEdit::set("buses[0].effects[2].type", "Pan"),
        ]
    );
    assert_eq!(
        plan_remove_effect(CHAIN, "Music", 1).unwrap(),
        vec![FieldEdit::Remove {
            path: "buses[0].effects".to_string(),
            index: 1
        }]
    );
    assert_eq!(
        plan_move_effect(CHAIN, "Music", 0, 1).unwrap(),
        vec![FieldEdit::Move {
            path: "buses[0].effects".to_string(),
            index: 0,
            to: 1
        }]
    );
    assert_eq!(
        plan_set_parameter(CHAIN, "Music", 0, "gain_db", -3.0).unwrap(),
        vec![FieldEdit::set("buses[0].effects[0].gain_db", "-3")]
    );

    assert!(matches!(
        plan_add_effect(CHAIN, "Music", "Nonsense", ""),
        Err(MixerPlanError::UnknownEffectKind { ref name }) if name == "Nonsense"
    ));
    assert!(matches!(
        plan_add_effect(CHAIN, "Nowhere", "Gain", ""),
        Err(MixerPlanError::MissingBus { ref bus }) if bus == "Nowhere"
    ));
    assert!(matches!(
        plan_remove_effect(CHAIN, "Music", 2),
        Err(MixerPlanError::MissingEffect { index: 2 })
    ));
    assert!(matches!(
        plan_move_effect(CHAIN, "Music", 0, 2),
        Err(MixerPlanError::MissingEffect { index: 2 })
    ));
    assert!(matches!(
        plan_set_parameter(CHAIN, "Music", 0, "gain_db", 1_000.0),
        Err(MixerPlanError::ParameterOutOfRange { .. })
    ));
    assert!(matches!(
        plan_set_parameter(CHAIN, "Music", 0, "nope", 1.0),
        Err(MixerPlanError::MissingParameter { ref available, .. }) if available.contains("gain_db")
    ));
}

#[test]
fn a_multiband_writes_each_band_where_the_runtime_reads_it() {
    let text = "type = \"acacia.audio.audiomixersettings\"\n\n[master]\nvolume_db = 0.0\n\n[[buses]]\nname = \"Music\"\nid = 1\n\n[[buses.effects]]\ntype = \"MultibandDynamics\"\n";
    let low = plan_set_parameter(text, "Music", 0, "low_attack_ms", 5.0).unwrap();
    assert_eq!(
        low,
        vec![
            FieldEdit::set("buses[0].effects[0].bands", "[]"),
            FieldEdit::Add {
                path: "buses[0].effects[0].bands".to_string()
            },
            FieldEdit::Add {
                path: "buses[0].effects[0].bands".to_string()
            },
            FieldEdit::Add {
                path: "buses[0].effects[0].bands".to_string()
            },
            FieldEdit::set("buses[0].effects[0].bands[0].attack_ms", "5"),
        ]
    );
    let top = plan_set_parameter(text, "Music", 0, "top_attack_ms", 5.0).unwrap();
    assert_eq!(
        top,
        vec![
            FieldEdit::set("buses[0].effects[0].top_band", "{}"),
            FieldEdit::set("buses[0].effects[0].top_band.attack_ms", "5"),
        ]
    );
    assert!(matches!(
        plan_set_parameter(text, "Music", 0, "top_mix", 1.0),
        Err(MixerPlanError::LiveOnlyParameter { .. })
    ));
}

#[test]
fn what_the_editor_does_not_know_is_shown_and_refused_and_kept() {
    let text = format!("{CHAIN}future_knob = 3\n\n[[buses.effects]]\ntype = \"FutureVerb\"\nsize = 9.0\n");
    let chain = bus_chain(&text, "Music").unwrap();
    let shown = chain.text();
    assert!(
        shown.contains("1: Bitcrusher") && shown.contains("kept as written: future_knob = 3"),
        "{shown}"
    );
    assert!(
        shown.contains("2: FutureVerb, not known to this editor, kept as written: size = 9.0"),
        "{shown}"
    );
    let refused = plan_set_parameter(&text, "Music", 2, "size", 1.0).unwrap_err();
    assert!(
        matches!(refused, MixerPlanError::UnknownEditableEffect { index: 2, ref name } if name == "FutureVerb"),
        "{refused}"
    );
    // A known effect's edit names only its own key.
    assert_eq!(
        plan_set_parameter(&text, "Music", 1, "bits", 4.0).unwrap(),
        vec![FieldEdit::set("buses[0].effects[1].bits", "4")]
    );
}

#[test]
fn a_live_rack_moves_and_bypasses_and_the_pcm_says_so() {
    let game = Game::of(CHAIN, vec![LEVEL; FRAMES]);
    assert_plays(&game, 0.0);

    let mut rack = LiveRack::default();
    rack.select(&mix(&game), &music(), 0).unwrap();
    rack.move_to(&game, 1).unwrap();
    assert_plays(&game, 0.125);

    let shown = live_chain_text(music().chain(&mix(&game)).unwrap(), rack.selected());
    assert!(
        shown.contains("0: Bitcrusher") && shown.contains("> 1: Gain"),
        "the selection follows its effect: {shown}"
    );

    rack.set_bypass(&game, true).unwrap();
    assert_plays(&game, LEVEL);
    let shown = live_chain_text(music().chain(&mix(&game)).unwrap(), rack.selected());
    assert!(shown.contains("> 1: Gain, bypassed"), "{shown}");
    rack.set_bypass(&game, false).unwrap();
    assert_plays(&game, 0.125);

    rack.set_parameter(&game, &mix(&game), "gain_db", 0.0).unwrap();
    assert_plays(&game, LEVEL);
}

#[test]
fn a_stale_handle_is_refused_and_never_reaches_what_replaced_it() {
    let game = Game::of(CHAIN, vec![LEVEL; FRAMES]);
    let before = mix(&game);
    let mut stale = LiveRack::default();
    stale.select(&before, &music(), 0).unwrap();
    let held = stale.selected().unwrap();

    let mut other = LiveRack::default();
    other.select(&before, &music(), 0).unwrap();
    other.remove(&game).unwrap();
    assert_eq!(other.selected(), None, "removing lets go of the handle");
    settled(&game);

    LiveRack::add(&game, &mix(&game), &music(), "Gain").unwrap();
    settled(&game);
    let after = mix(&game);
    let fresh = music().chain(&after).unwrap()[1].handle;
    assert_ne!(fresh, held);

    let mut current = LiveRack::default();
    current.select(&after, &music(), 1).unwrap();
    current.set_parameter(&game, &after, "gain_db", -12.0412).unwrap();
    assert_plays(&game, 0.125);

    let sent = game.sent.get();
    stale.set_bypass(&game, true).unwrap_err();
    stale.move_to(&game, 0).unwrap_err();
    assert_eq!(game.sent.get(), sent, "the game refused both");
    let refused = stale.set_parameter(&game, &after, "gain_db", 0.0).unwrap_err();
    assert!(matches!(refused, LiveMixError::StaleEffectSelection), "{refused}");
    assert_plays(&game, 0.125);
    stale.remove(&game).unwrap_err();
    assert_eq!(stale.selected(), Some(held), "a refused removal holds on");
    assert_eq!(music().chain(&mix(&game)).unwrap().len(), 2);
}

#[test]
fn a_value_out_of_range_never_goes_to_the_game() {
    let game = Game::of(CHAIN, vec![LEVEL; FRAMES]);
    let sent = game.sent.get();
    let mut rack = LiveRack::default();
    let no_selection = rack.set_bypass(&game, true).unwrap_err();
    assert!(matches!(no_selection, LiveMixError::NoEffectSelected), "{no_selection}");
    rack.select(&mix(&game), &music(), 0).unwrap();
    let refused = rack.set_parameter(&game, &mix(&game), "gain_db", 1_000.0).unwrap_err();
    assert!(
        matches!(refused, LiveMixError::Plan(MixerPlanError::ParameterOutOfRange { .. })),
        "{refused}"
    );
    let unknown = rack.set_parameter(&game, &mix(&game), "nope", 0.0).unwrap_err();
    assert!(
        matches!(unknown, LiveMixError::MissingParameter { kind: "Gain", ref name } if name == "nope"),
        "{unknown}"
    );
    assert_eq!(game.sent.get(), sent);
}

#[test]
fn a_whole_number_parameter_takes_only_whole_numbers_in_its_range() {
    let steps = acacia_audio_effects::engine::integer_parameter("steps", 0, 4, 1);
    assert_eq!(
        parameter_value(&steps, 3.0).unwrap(),
        AudioEffectParameterValue::Integer(3)
    );
    let fraction = parameter_value(&steps, 2.5).unwrap_err();
    assert!(
        matches!(
            fraction,
            MixerPlanError::ParameterOutOfRange {
                ref name,
                ref min,
                ref max,
                value,
            } if name == "steps" && min == "0" && max == "4" && value == 2.5
        ),
        "{fraction}"
    );
    assert!(matches!(
        parameter_value(&steps, 5.0),
        Err(MixerPlanError::ParameterOutOfRange { .. })
    ));
}

#[test]
fn a_live_target_is_a_bus_or_a_voice() {
    assert_eq!(LiveTarget::parse(" ").unwrap(), LiveTarget::Bus("Master".to_string()));
    assert_eq!(LiveTarget::parse("Music").unwrap(), music());
    assert!(matches!(
        LiveTarget::parse("voice 7").unwrap(),
        LiveTarget::Voice(voice) if voice.raw() == 7
    ));
    assert!(LiveTarget::parse("voice x").is_err());

    let game = Game::of(CHAIN, vec![LEVEL; FRAMES]);
    let mix = mix(&game);
    assert!(LiveTarget::Bus("Nowhere".to_string()).chain(&mix).is_err());
    let voice = &mix.voices[0];
    let chain = LiveTarget::Voice(voice.id).chain(&mix).unwrap();
    assert_eq!(live_chain_text(chain, None), "No effects playing.");
}

fn registered(fault_count: u64) -> AudioProcessorsInspection {
    AudioProcessorsInspection {
        factories: vec![AudioProcessorInspection {
            id: AudioProcessorId(1),
            name: "com.acme.echo".to_string(),
            kind: AudioProcessorKind::Effect,
            live_instances: 2,
            fault_count,
            parameters: vec![AudioEffectParameterInfo::new("time", 0.0, 2.0, 1.0)],
        }],
        plugins: Vec::new(),
    }
}

#[test]
fn processors_show_what_the_game_has_and_their_faults() {
    assert!(processors_text(None).contains("not checked"));
    let shown = processors_text(Some(&registered(3)));
    assert_eq!(shown, "com.acme.echo: available, Effect, live 2, faults 3");
    let none = AudioProcessorsInspection {
        factories: Vec::new(),
        plugins: Vec::new(),
    };
    assert!(processors_text(Some(&none)).contains("no registered"));
}

const EVENT: &str = "type = \"acacia.audio.audioevent\"\nname = \"footstep\"\nbus = \"Master\"\npriority = 128\nmax_instances = 4\nstealing = \"none\"\n\n[instrument]\ntype = \"single\"\nclip = \"project://assets/step.wav\"\n";

#[track_caller]
fn event_chain(text: &str) -> Vec<acacia_audio::AudioEffectPreset> {
    toml::from_str::<AudioEventDefinition>(text).unwrap().effects
}

#[test]
fn a_voice_chain_edits_keep_the_event_and_read_back() {
    let text = voice_add_builtin(EVENT, "Gain", "").unwrap();
    let text = voice_add_registered(&text, "com.acme.echo").unwrap();
    assert!(text.contains("footstep"));
    assert_eq!(event_chain(&text).len(), 2);

    let text = voice_set_parameter(&text, 0, "gain_db", -6.0, None).unwrap();
    let text = voice_set_bypass(&text, 0, true).unwrap();
    let chain = event_chain(&text);
    assert!(chain[0].bypass);
    assert_eq!(
        toml::Table::try_from(&chain[0].effect).unwrap()["gain_db"].as_float(),
        Some(-6.0)
    );

    let moved = voice_move(&text, 0, 1).unwrap();
    let shown = voice_chain_text(&moved, None).unwrap();
    assert!(shown.starts_with("0: com.acme.echo [not checked"), "{shown}");
    assert!(shown.contains("1: Gain gain_db = -6.0, bypassed"), "{shown}");

    let removed = voice_remove(&text, 0).unwrap();
    let removed = voice_remove(&removed, 0).unwrap();
    assert!(event_chain(&removed).is_empty());
    assert_eq!(
        voice_chain_text(&removed, None).unwrap(),
        "No effects on this event's voices."
    );

    assert!(matches!(
        voice_remove(&removed, 0),
        Err(MixerDocumentError::MissingVoiceEffect { index: 0 })
    ));
    assert!(matches!(
        voice_add_builtin(EVENT, "Nonsense", ""),
        Err(MixerDocumentError::Plan(MixerPlanError::UnknownEffectKind { .. }))
    ));
    assert!(matches!(
        voice_add_registered(EVENT, ""),
        Err(MixerDocumentError::EmptyProcessorName)
    ));
    assert!(matches!(
        voice_set_parameter(&text, 0, "gain_db", 1_000.0, None),
        Err(MixerDocumentError::Plan(MixerPlanError::ParameterOutOfRange { .. }))
    ));
}

#[test]
fn a_voice_chain_runs_no_more_than_the_runtime_allows() {
    let mut text = EVENT.to_string();
    for _ in 0..8 {
        text = voice_add_builtin(&text, "Gain", "").unwrap();
    }
    assert_eq!(event_chain(&text).len(), 8);
    assert!(matches!(
        voice_add_builtin(&text, "Gain", ""),
        Err(MixerDocumentError::VoiceChainLimitReached { limit: 8 })
    ));
}

#[test]
fn a_registered_processor_is_set_by_what_the_game_says_and_kept_when_missing() {
    let text = format!(
        "{EVENT}\n[[effects]]\nbypass = true\nfuture_knob = 3\nparameters = [[4, {{ Float = 0.25 }}]]\n\n[effects.effect]\nprocessor = \"com.none.echo\"\n"
    );
    let game = registered(1);

    let missing = voice_chain_text(&text, Some(&game)).unwrap();
    assert!(missing.contains("com.none.echo [missing:"), "{missing}");
    assert!(missing.contains(", bypassed"), "{missing}");
    assert!(missing.contains("parameters = [[4,"), "{missing}");
    assert!(missing.contains("kept as written: future_knob = 3"), "{missing}");
    assert!(matches!(
        voice_set_parameter(&text, 0, "time", 0.5, Some(&game)),
        Err(MixerDocumentError::ProcessorMissing { ref processor }) if processor == "com.none.echo"
    ));
    assert!(matches!(
        voice_set_parameter(&text, 0, "time", 0.5, None),
        Err(MixerDocumentError::ProcessorUnchecked { ref processor }) if processor == "com.none.echo"
    ));

    // Any edit elsewhere leaves the missing processor's entry as it was.
    let added = voice_add_builtin(&text, "Gain", "").unwrap();
    let kept: toml::Table = toml::from_str(&added).unwrap();
    let kept = kept["effects"][0].as_table().unwrap();
    assert_eq!(kept["future_knob"].as_integer(), Some(3));
    assert_eq!(kept["bypass"].as_bool(), Some(true));
    assert!(kept["parameters"][0].as_array().is_some());
    assert_eq!(kept["effect"]["processor"].as_str(), Some("com.none.echo"));

    let on_game = text.replace("com.none.echo", "com.acme.echo");
    let shown = voice_chain_text(&on_game, Some(&game)).unwrap();
    assert!(shown.contains("available, live 2, faults 1"), "{shown}");
    let set = voice_set_parameter(&on_game, 0, "time", 0.5, Some(&game)).unwrap();
    let chain = event_chain(&set);
    assert_eq!(chain[0].parameters.len(), 2, "the row it does not name stays");
    assert!(matches!(
        voice_set_parameter(&on_game, 0, "time", 9.0, Some(&game)),
        Err(MixerDocumentError::Plan(MixerPlanError::ParameterOutOfRange { .. }))
    ));
    assert!(matches!(
        voice_set_parameter(&on_game, 0, "nope", 0.5, Some(&game)),
        Err(MixerDocumentError::MissingProcessorParameter { ref name, .. }) if name == "nope"
    ));
}
