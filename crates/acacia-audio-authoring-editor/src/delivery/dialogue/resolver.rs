//! What the engine plays for a set of labels. An engine with no output starts
//! the event over and over, with a silent stand-in for each line, so the test
//! needs nothing of the project loaded and can only say what the game would.

use acacia_audio::engine::AudioBanksInternal as _;
use acacia_audio::engine::AudioClipInternal;
use std::sync::Arc;

use acacia_app::App;
use acacia_audio::{
    Audio, AudioBankAsset, AudioClip, AudioError, AudioEventDefinition, AudioEventId, AudioEventParameterFlags,
    AudioEvents, AudioFade, AudioMixerSettings, AudioPlugin, EventInstance, EventState, Instrument, Quantization,
    engine::AudioState,
};
use acacia_audio_event_model::dialogue::DialogueEvent;
use acacia_loader::AssetLoaderPlugin;
use acacia_script_host::editor::AssetId;

use crate::event::event_template;
use acacia_audio_session_editor::document::parse_document;

/// What one start played: the line, or what the engine reported instead.
pub(super) type Pick = Result<String, String>;

const BANK: &str = "dialogue-test";
const CLIP: &str = "clip";
const FALLBACK: &str = "fallback";
const EVENT_CAPACITY: usize = 512;
/// Rounds of the engine's frame and a render that see a stopped line let go.
const STOP_ROUNDS: usize = 4;
const STOP_FRAMES: usize = 64;

/// A stand-in's reference in the test's bank, and how the result names it.
type Lines = Vec<(String, String)>;

/// What `starts` starts of the event play with `labels` on its arguments, in
/// order. The same `seed` gives the same order.
pub(super) fn rehearse(
    event: &AudioEventDefinition,
    dialogue: &DialogueEvent,
    labels: &[String],
    seed: u64,
    starts: usize,
) -> Result<Vec<Pick>, String> {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(AudioMixerSettings::default());
    app.add_plugin(AudioPlugin::without_output());

    let (definition, lines) = stage(&app, event, dialogue)?;
    let mut events =
        AudioEvents::new(AudioState::of(&app.world.resource::<Audio>()), EVENT_CAPACITY, seed).map_err(text)?;
    let root = events.create(Arc::new(definition)).map_err(text)?;
    *app.world.resource_mut::<AudioEvents>() = events;

    (0..starts)
        .map(|_| start_once(&mut app, root, &dialogue.arguments, labels, &lines))
        .collect()
}

fn text(error: AudioError) -> String {
    error.to_string()
}

/// A bank of stand-ins, and the event with its lines pointed at them. Only what
/// the pick reads stays of the event, with its parameters open to the test.
fn stage(
    app: &App,
    event: &AudioEventDefinition,
    dialogue: &DialogueEvent,
) -> Result<(AudioEventDefinition, Lines), String> {
    let template = |name: &str| -> Result<AudioEventDefinition, String> {
        parse_document(&event_template(name)).map_err(|diagnostic| diagnostic.message)
    };
    let audio = app.world.resource::<Audio>();
    let state = AudioState::of(&audio);
    let banks = state.banks();
    let bank = banks.create(BANK).map_err(text)?;
    let clip = AudioClip::buffered(vec![0.0; 4_800].into(), 48_000, 1, 4_800, 0.1);
    banks
        .insert(bank, CLIP, AudioBankAsset::Clip(AssetId::new(), Arc::new(clip)))
        .map_err(text)?;
    let clip = banks.asset_reference(bank, CLIP).map_err(text)?;

    let mut lines = Lines::new();
    let mut add = |name: &str, shown: String| -> Result<String, String> {
        let mut line = template(name)?;
        line.instrument = Instrument::Single { clip: clip.clone() };
        banks
            .insert(bank, name, AudioBankAsset::Event(AssetId::new(), Arc::new(line.into())))
            .map_err(text)?;
        let reference = banks.asset_reference(bank, name).map_err(text)?;
        lines.push((reference.clone(), shown));
        Ok(reference)
    };
    let mut standing_in = dialogue.clone();
    standing_in.child = Default::default();
    for (index, entry) in standing_in.entries.iter_mut().enumerate() {
        entry.event = add(&format!("line{index}"), entry.event.clone())?;
    }
    if let Some(fallback) = &mut standing_in.fallback {
        *fallback = add(FALLBACK, format!("{fallback} (fallback)"))?;
    }

    let mut definition = template(&event.name)?;
    definition.parameters.clone_from(&event.parameters);
    for parameter in &mut definition.parameters {
        parameter.flags = AudioEventParameterFlags::empty();
    }
    definition.instrument = Instrument::Dialogue(standing_in);
    Ok((definition, lines))
}

/// Start the event, see what it played, and stop it for the next start.
fn start_once(
    app: &mut App,
    root: AudioEventId,
    arguments: &[String],
    labels: &[String],
    lines: &Lines,
) -> Result<Pick, String> {
    {
        let mut events = app.world.resource_mut::<AudioEvents>();
        for (argument, label) in arguments.iter().zip(labels) {
            events
                .set_parameter_label(root, argument, label)
                .map_err(|error| format!("'{label}' for {argument}: {error}"))?;
        }
        events.start(root, Quantization::Immediate).map_err(text)?;
    }
    app.update();
    let pick = played(&app.world.resource::<AudioEvents>(), root, lines)?;
    app.world
        .resource_mut::<AudioEvents>()
        .stop(root, AudioFade::IMMEDIATE)
        .map_err(text)?;
    for _ in 0..STOP_ROUNDS {
        app.update();
        AudioState::of(&app.world.resource::<Audio>())
            .render(STOP_FRAMES)
            .map_err(text)?;
    }
    if app.world.resource::<AudioEvents>().state(root) != EventState::Stopped {
        return Err("The event did not stop between starts.".to_owned());
    }
    Ok(pick)
}

fn played(events: &AudioEvents, root: AudioEventId, lines: &Lines) -> Result<Pick, String> {
    let Some(child) = events.child(root).map_err(text)? else {
        return Ok(Err(events
            .instance(root)
            .and_then(EventInstance::error)
            .unwrap_or("The event played no line.")
            .to_owned()));
    };
    let reference = events
        .instance(child)
        .map(EventInstance::asset_reference)
        .unwrap_or_default();
    lines
        .iter()
        .find(|(line, _)| line == reference)
        .map(|(_, shown)| Ok(shown.clone()))
        .ok_or_else(|| format!("The event played '{reference}', which is none of its lines."))
}
