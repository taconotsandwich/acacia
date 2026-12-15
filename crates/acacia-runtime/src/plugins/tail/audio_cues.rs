//! Composition-root adapter fulfilling UI's audio cue port with `acacia-audio`.
//!
//! `acacia-ui` never depends on `acacia-audio`; this bridge installs only when
//! both `acacia-ui` and `acacia-audio` are compiled and active in `RuntimeConfig`.

use std::sync::Arc;

use acacia_app::App;
use acacia_audio::{
    AudioClip, AudioConfig, AudioEventDefinition, AudioEvents, AudioPlayOptions, AudioState, Quantization,
    source_graph::{SourceGraphDefinition, SourceGraphOptions},
};
use acacia_core::{Asset, AssetId};
use acacia_ecs::World;
use acacia_loader::AssetServer;
use acacia_ui_api::audio_cue::{AudioCueSource, UiAudioCuePlayer, UiAudioCuePort, UiAudioCueRequest};

pub(super) fn install(app: &mut App) {
    if let Some(player) = app.world.get_resource_mut::<UiAudioCuePlayer>() {
        if !player.has_port() {
            player.set_port(RuntimeUiAudioCuePort);
        }
    } else {
        app.add_resource(UiAudioCuePlayer::with_port(RuntimeUiAudioCuePort));
    }
}

struct RuntimeUiAudioCuePort;

enum ResolvedCueAsset {
    Event(Arc<AudioEventDefinition>),
    Graph(Arc<SourceGraphDefinition>, u32, Vec<(String, Arc<AudioClip>)>),
    Clip(Arc<AudioClip>),
}

impl UiAudioCuePort for RuntimeUiAudioCuePort {
    fn play(&mut self, world: &World, request: UiAudioCueRequest<'_>) {
        if !request.volume.is_finite() || request.volume <= 0.0 {
            return;
        }
        let Some(asset) = load_cue_asset(world, request.source) else {
            return;
        };
        match asset {
            ResolvedCueAsset::Event(definition) => play_event(world, definition, request.volume),
            ResolvedCueAsset::Graph(definition, sample_rate, clips) => {
                play_graph(world, &definition, sample_rate, &clips, request.volume);
            }
            ResolvedCueAsset::Clip(clip) => play_clip(world, &clip, request.volume),
        }
    }
}

fn load_cue_asset(world: &World, source: &AudioCueSource) -> Option<ResolvedCueAsset> {
    let resources = world.resources();
    let server = resources.borrow::<AssetServer>()?;
    let id = match source {
        AudioCueSource::None => return None,
        AudioCueSource::Asset(id) => *id,
        AudioCueSource::Url(url) => server.key_to_id(url).or_else(|| {
            let raw_id = url
                .split_once(':')
                .and_then(|(scheme, rest)| scheme.eq_ignore_ascii_case("asset").then_some(rest))
                .unwrap_or(url);
            raw_id.parse::<AssetId>().ok()
        })?,
    };
    let hinted_type = server.type_name_for_id(id);

    if hinted_type.as_deref() == Some(<AudioEventDefinition as Asset>::TYPE_NAME) {
        return server
            .load::<AudioEventDefinition>(id)
            .get()
            .map(ResolvedCueAsset::Event);
    }
    if hinted_type.as_deref() == Some(<SourceGraphDefinition as Asset>::TYPE_NAME) {
        let definition = server.load::<SourceGraphDefinition>(id).get()?;
        let sample_rate = resources
            .borrow::<AudioConfig>()
            .map_or(48_000, |config| config.sample_rate);
        let clips = preload_graph_clips(&server);
        return Some(ResolvedCueAsset::Graph(definition, sample_rate, clips));
    }
    if hinted_type.as_deref() == Some(<AudioClip as Asset>::TYPE_NAME) {
        return server.load::<AudioClip>(id).get().map(ResolvedCueAsset::Clip);
    }

    if let Some(definition) = server
        .get_handle::<AudioEventDefinition>(id)
        .and_then(|handle| handle.get())
    {
        return Some(ResolvedCueAsset::Event(definition));
    }
    if let Some(definition) = server
        .get_handle::<SourceGraphDefinition>(id)
        .and_then(|handle| handle.get())
    {
        let sample_rate = resources
            .borrow::<AudioConfig>()
            .map_or(48_000, |config| config.sample_rate);
        let clips = preload_graph_clips(&server);
        return Some(ResolvedCueAsset::Graph(definition, sample_rate, clips));
    }
    server.load::<AudioClip>(id).get().map(ResolvedCueAsset::Clip)
}

fn preload_graph_clips(server: &AssetServer) -> Vec<(String, Arc<AudioClip>)> {
    server
        .entry_ids_matching(|entry| entry.type_name == <AudioClip as Asset>::TYPE_NAME)
        .into_iter()
        .filter_map(|clip_id| {
            let key = server.id_to_path(clip_id)?;
            let clip = server.get_handle::<AudioClip>(clip_id).and_then(|h| h.get())?;
            Some((key, clip))
        })
        .collect()
}

fn play_clip(world: &World, clip: &AudioClip, volume: f32) {
    let resources = world.resources();
    let Some(mut state) = resources.borrow_mut::<AudioState>() else {
        return;
    };
    let options = AudioPlayOptions {
        volume,
        ..AudioPlayOptions::default()
    };
    if let Err(err) = state.play(clip, &options) {
        tracing::debug!("UI audio cue clip playback skipped: {err}");
    }
}

fn play_graph(
    world: &World,
    definition: &SourceGraphDefinition,
    sample_rate: u32,
    clips: &[(String, Arc<AudioClip>)],
    volume: f32,
) {
    let resources = world.resources();
    let Some(mut state) = resources.borrow_mut::<AudioState>() else {
        return;
    };
    let options = SourceGraphOptions {
        tail_seconds: 0.0,
        control_capacity: 16,
    };
    let Ok(prepared) = definition.prepare(&state.memory(), None, sample_rate, options, |clip_key| {
        clips
            .iter()
            .find(|(key, _)| key == clip_key)
            .map(|(_, clip)| clip.clone())
    }) else {
        return;
    };
    let play_options = AudioPlayOptions {
        volume,
        ..AudioPlayOptions::default()
    };
    if let Err(err) = state.play(&prepared, &play_options) {
        tracing::debug!("UI audio cue source graph playback skipped: {err}");
    }
}

fn play_event(world: &World, definition: Arc<AudioEventDefinition>, volume: f32) {
    let resources = world.resources();
    let Some(mut events) = resources.borrow_mut::<AudioEvents>() else {
        return;
    };
    let Ok(id) = events.create(definition) else {
        return;
    };
    let _ = events.set_volume(id, volume);
    let _ = events.start(id, Quantization::Immediate);
    let _ = events.release(id);
}

#[cfg(all(test, feature = "test-support"))]
#[path = "../../tests/plugins/tail/audio_cues.rs"]
mod tests;
