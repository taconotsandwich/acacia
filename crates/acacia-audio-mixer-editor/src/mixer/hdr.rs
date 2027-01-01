//! The HDR windows a mixer declares, one to a bus. What a window does to a level
//! is measured through the runtime, which keeps its rule to itself. How far a
//! window has moved in a playing game has no reading yet, so the page shows what
//! its voices render at, which includes it.

use acacia_app::App;
use acacia_audio::engine::AudioClipInternal;
use acacia_audio::engine::AudioMixerInternal as _;
use acacia_audio::engine::RawId as _;
use acacia_audio::engine::Validate;
use acacia_audio::{
    Audio, AudioClip, AudioFade, AudioHdrConfig, AudioHdrReleaseMode, AudioInspection, AudioLiveEdit, AudioMixer,
    AudioMixerSettings, AudioPlayOptions, AudioPlugin, AudioSpeakerLayout, engine::AudioState,
};
use acacia_audio_mixer::config::AudioBusConfig;
use acacia_audio_mixer::event::automation::MASTER_BUS;
use acacia_loader::AssetLoaderPlugin;

use acacia_audio_session_editor::document::FieldEdit;

use super::console::MixSource;
use super::error::{LiveMixError, MixerPlanError};
use super::plans::{bus_index, checked, declared_mixer};
use acacia_audio_session_editor::catalog::load_mixer;

pub(super) const NO_GAME: &str = "No game is playing.";

const RATE: u32 = 48_000;
const BLOCK: usize = 128;
const SETTLE_BLOCKS: usize = 4;
/// The window reads a voice's gains, not its samples, so a quiet clip measures
/// any level without clipping anything on its way out.
const CLIP_LEVEL: f32 = 0.01;
const VIEW_BUS: &str = "Window";
/// The levels a view measures, in dB over the threshold.
const OFFSETS_DB: [f32; 5] = [-12.0, -6.0, 0.0, 6.0, 12.0];

/// The window the mixer declares on `bus`, which may be Master.
pub fn window_of(config: &AudioMixerSettings, bus: &str) -> Result<Option<AudioHdrConfig>, MixerPlanError> {
    if bus == MASTER_BUS {
        return Ok(config.master.hdr);
    }
    Ok(config.buses[bus_index(config, bus)?].hdr)
}

fn mode_text(mode: AudioHdrReleaseMode) -> &'static str {
    match mode {
        AudioHdrReleaseMode::Exponential => "exponential",
        AudioHdrReleaseMode::Linear => "linear",
    }
}

/// Parse a release mode, which is one of the file's names for it.
pub fn parse_release_mode(text: &str) -> Result<AudioHdrReleaseMode, MixerPlanError> {
    match text {
        "exponential" => Ok(AudioHdrReleaseMode::Exponential),
        "linear" => Ok(AudioHdrReleaseMode::Linear),
        _ => Err(MixerPlanError::InvalidReleaseMode { value: text.to_owned() }),
    }
}

/// Give `bus` this window, which is one undo step however many values it takes.
pub fn plan_set_window(text: &str, bus: &str, window: &AudioHdrConfig) -> Result<Vec<FieldEdit>, MixerPlanError> {
    let mut edits = Vec::new();
    let mut config;
    let declared;
    let path = if bus == MASTER_BUS {
        config = load_mixer(text)?;
        let table = acacia_app::decode_authored_settings_table(text.as_bytes())?;
        if !table.contains_key("master") {
            edits.push(FieldEdit::set("master", "{}"));
        }
        declared = config.master.hdr.is_some();
        config.master.hdr = Some(*window);
        "master.hdr".to_string()
    } else {
        config = declared_mixer(text)?;
        let index = bus_index(&config, bus)?;
        declared = config.buses[index].hdr.is_some();
        config.buses[index].hdr = Some(*window);
        format!("buses[{index}].hdr")
    };
    checked(&config)?;
    if !declared {
        edits.push(FieldEdit::set(path.clone(), "{}"));
    }
    edits.extend([
        FieldEdit::set(format!("{path}.threshold_db"), window.threshold_db.to_string()),
        FieldEdit::set(format!("{path}.ratio"), window.ratio.to_string()),
        FieldEdit::set(format!("{path}.attack_seconds"), window.attack_seconds.to_string()),
        FieldEdit::set(format!("{path}.release_seconds"), window.release_seconds.to_string()),
        FieldEdit::set(format!("{path}.release_mode"), mode_text(window.release_mode)),
    ]);
    Ok(edits)
}

/// Take the window off `bus`.
pub fn plan_remove_window(text: &str, bus: &str) -> Result<Vec<FieldEdit>, MixerPlanError> {
    let config = load_mixer(text)?;
    if window_of(&config, bus)?.is_none() {
        return Err(MixerPlanError::NoHdrWindow { bus: bus.to_owned() });
    }
    let path = if bus == MASTER_BUS {
        "master.hdr".to_string()
    } else {
        format!("buses[{}].hdr", bus_index(&config, bus)?)
    };
    Ok(vec![FieldEdit::set(path, "")])
}

fn describe(window: &AudioHdrConfig) -> String {
    format!(
        "threshold {} dB, ratio {}, attack {} s, release {} s {}",
        window.threshold_db,
        window.ratio,
        window.attack_seconds,
        window.release_seconds,
        mode_text(window.release_mode),
    )
}

/// Every window the file declares.
pub fn windows_text(text: &str) -> String {
    let config = match load_mixer(text) {
        Ok(config) => config,
        Err(problem) => return problem.to_string(),
    };
    let lines = std::iter::once((MASTER_BUS, &config.master.hdr))
        .chain(config.buses.iter().map(|bus| (bus.name.as_str(), &bus.hdr)))
        .filter_map(|(bus, window)| Some(format!("{bus}: {}", describe(window.as_ref()?))))
        .collect::<Vec<_>>();
    if lines.is_empty() {
        return "No bus has an HDR window.".to_string();
    }
    lines.join("\n")
}

/// One level through a window, once it has settled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowPoint {
    pub input_db: f32,
    pub reduction_db: f32,
    pub output_db: f32,
}

struct ViewMix {
    app: App,
    bus: acacia_audio::AudioBusId,
    voice: acacia_audio::AudioVoiceId,
}

impl ViewMix {
    fn new() -> Result<Self, MixerPlanError> {
        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        app.add_resource(AudioMixerSettings {
            mix_layout: Some(AudioSpeakerLayout::mono()),
            sample_rate: RATE,
            buffer_size: BLOCK as u32,
            buses: vec![AudioBusConfig {
                name: VIEW_BUS.to_string(),
                ..Default::default()
            }],
            ..Default::default()
        });
        app.add_plugin(AudioPlugin::without_output());
        let bus = app
            .world
            .resource::<AudioMixer>()
            .find_bus(VIEW_BUS)
            .ok_or(MixerPlanError::ViewMixMissingBus)?;
        let frames = BLOCK * 16;
        let clip = AudioClip::buffered(
            vec![CLIP_LEVEL; frames].into(),
            RATE,
            1,
            frames as u64,
            frames as f64 / f64::from(RATE),
        );
        let options = AudioPlayOptions {
            bus,
            looping: true,
            ..Default::default()
        };
        let voice = AudioState::of_mut(&mut app.world.resource_mut::<Audio>()).play(&clip, &options)?;
        Ok(Self { app, bus, voice })
    }

    fn level_db(&self) -> Result<f32, MixerPlanError> {
        let audio = self.app.world.resource::<Audio>();
        let state = AudioState::of(&audio);
        let mut block = Vec::new();
        for _ in 0..SETTLE_BLOCKS {
            block = state.render(BLOCK)?;
        }
        let energy: f32 = block.iter().map(|sample| sample * sample).sum();
        Ok(10.0 * (energy / block.len() as f32).log10())
    }

    fn with_window(&mut self, window: Option<AudioHdrConfig>) -> Result<f32, MixerPlanError> {
        AudioState::of_mut(&mut self.app.world.resource_mut::<Audio>()).set_bus_hdr(self.bus, window)?;
        self.level_db()
    }

    fn point(&mut self, window: AudioHdrConfig, input_db: f32) -> Result<WindowPoint, MixerPlanError> {
        let gain = 10.0_f32.powf(input_db / 20.0);
        AudioState::of_mut(&mut self.app.world.resource_mut::<Audio>()).set_volume(
            self.voice,
            gain,
            AudioFade::default(),
        )?;
        let open = self.with_window(None)?;
        let held = self.with_window(Some(window))?;
        let reduction_db = open - held;
        Ok(WindowPoint {
            input_db,
            reduction_db,
            output_db: input_db - reduction_db,
        })
    }
}

/// Levels around the threshold, as the runtime holds them once `window` has
/// settled. Attack and release shape only how it gets there.
pub fn window_view(window: &AudioHdrConfig) -> Result<Vec<WindowPoint>, MixerPlanError> {
    window.validate()?;
    let settled = AudioHdrConfig {
        attack_seconds: 0.0,
        release_seconds: 0.0,
        ..*window
    };
    let mut mix = ViewMix::new()?;
    let points = OFFSETS_DB
        .iter()
        .map(|offset| mix.point(settled, window.threshold_db + offset))
        .collect::<Result<Vec<_>, _>>();
    let _ = mix.app.shutdown();
    points
}

pub fn window_view_text(window: &AudioHdrConfig) -> Result<String, MixerPlanError> {
    let mut lines = vec![describe(window), "Level in, held down by, level out:".to_string()];
    lines.extend(window_view(window)?.iter().map(|point| {
        format!(
            "{:.1} dB, {:.1} dB, {:.1} dB",
            point.input_db, point.reduction_db, point.output_db
        )
    }));
    Ok(lines.join("\n"))
}

/// Send the file's window on `bus` to the game, so it holds without a restart.
pub fn send_window(source: &dyn MixSource, text: &str, bus: &str) -> Result<(), LiveMixError> {
    let window = window_of(&load_mixer(text)?, bus)?;
    source.update();
    let seen = source.observation().ok_or(LiveMixError::NoGame { detail: None })?;
    let id = seen
        .snapshot
        .buses
        .iter()
        .find(|running| running.path == bus)
        .map(|running| running.id)
        .ok_or_else(|| LiveMixError::MissingBus { bus: bus.to_owned() })?;
    let edit: AudioLiveEdit = serde_json::from_value(serde_json::json!({
        "operation": "mix",
        "edit": { "operation": "bus_hdr", "bus": id, "config": window },
    }))?;
    source.send(edit)?;
    source
        .refusal()
        .map_or(Ok(()), |reason| Err(LiveMixError::GameRefused(reason)))
}

/// What the voices through `bus` render at, each window on their way included.
pub fn live_window_text(mix: &AudioInspection, bus: &str) -> String {
    let Some(inspection) = &mix.mix else {
        return "No voice is playing in the game.".to_string();
    };
    let lines = inspection
        .voices
        .iter()
        .filter(|voice| voice.bus_path.iter().any(|path| path == bus))
        .map(|voice| {
            format!(
                "Voice {} renders at {:.1} dB.",
                voice.voice.raw(),
                20.0 * voice.rendered_gain.max(f32::MIN_POSITIVE).log10()
            )
        })
        .collect::<Vec<_>>();
    if lines.is_empty() {
        return format!("No voice plays through '{bus}'.");
    }
    lines.join("\n")
}
