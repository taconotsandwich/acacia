use crate::AudioEvents;
use acacia_audio_clock::BeatClock;
use acacia_audio_core::AudioError;
use acacia_audio_device::{Audio, AudioMixer, AudioNotice, AudioState};
pub(crate) fn audio_snapshot_update(mut mixer: ResMut<'_, AudioMixer>) {
    let _ = mixer.update_snapshots();
}
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_ecs::Active;
use acacia_ecs::{EventWriter, Res, ResMut};
use acacia_loader::server::AssetServer;

/// An event's reference to an asset, as an asset id or an asset key.
pub(crate) fn resolve_asset<T: acacia_core::Asset>(
    assets: &AssetServer,
    path: &str,
) -> Result<acacia_loader::Handle<T>, AudioError> {
    if let Ok(id) = path.parse::<acacia_core::AssetId>() {
        return Ok(assets.load(id));
    }
    assets
        .load_key(path)
        .map_err(|error| AudioError::InvalidEvent(error.to_string()))
}

#[allow(clippy::too_many_arguments)] // ECS parameters declare each resource and query access.
pub(crate) fn audio_event_update(
    mut events: ResMut<'_, AudioEvents>,
    mut audio: ResMut<'_, Audio>,
    mut mixer: ResMut<'_, AudioMixer>,
    mut beat: ResMut<'_, BeatClock>,
    assets: Res<'_, AssetServer>,
    mut notices: EventWriter<'_, AudioNotice>,
    mut engine_events: Option<ResMut<'_, acacia_events::EngineEventQueue>>,
    time: Option<Res<'_, acacia_app::Time>>,
    #[cfg(feature = "dimension-3d")] positions_3d: acacia_ecs::Query<
        '_,
        (acacia_core::Entity, &'static acacia_ecs::WorldTransform3D),
        Active,
    >,
    #[cfg(feature = "dimension-2d")] positions_2d: acacia_ecs::Query<
        '_,
        (acacia_core::Entity, &'static acacia_ecs::WorldTransform2D),
        Active,
    >,
) {
    events.update_spatial(
        time.map_or(0.0, |time| time.delta_secs()),
        |placement| match placement {
            #[cfg(feature = "dimension-3d")]
            acacia_audio_mixer::state::options::AudioPlacement::At3D(position) => Some(position),
            #[cfg(feature = "dimension-2d")]
            acacia_audio_mixer::state::options::AudioPlacement::At2D(position) => Some(position.extend(0.0)),
            #[cfg(feature = "dimension-3d")]
            acacia_audio_mixer::state::options::AudioPlacement::Attached3D(entity) => positions_3d
                .iter()
                .find(|(id, _)| *id == entity)
                .map(|(_, transform)| transform.position()),
            #[cfg(feature = "dimension-2d")]
            acacia_audio_mixer::state::options::AudioPlacement::Attached2D(entity) => positions_2d
                .iter()
                .find(|(id, _)| *id == entity)
                .map(|(_, transform)| transform.position().extend(0.0)),
        },
    );
    events.update(
        AudioState::of_mut(&mut audio),
        &mut mixer,
        &mut beat,
        |path| resolve_asset(&assets, path),
        |path| resolve_asset(&assets, path),
        |path| resolve_asset(&assets, path),
    );
    let sample_rate = beat.sample_rate();
    let drained: Vec<_> = events.drain_notices().collect();
    for notice in drained {
        if let Some(queue) = engine_events.as_deref_mut() {
            events.publish_notice_to_engine_queue(queue, &notice, sample_rate);
        }
        notices.send(notice);
    }
}

pub(crate) fn audio_concurrency_flush(
    mut audio: Option<ResMut<'_, Audio>>,
    beat: Option<Res<'_, BeatClock>>,
    mut notices: EventWriter<'_, AudioNotice>,
    mut engine_events: Option<ResMut<'_, acacia_events::EngineEventQueue>>,
) {
    let Some(audio) = audio.as_deref_mut() else {
        return;
    };
    let state = AudioState::of_mut(audio);
    let default_rate = beat.as_ref().map_or(0, |clock| clock.sample_rate());
    for decision in state.drain_concurrency_notices() {
        let rate = if decision.sample_rate != 0 {
            decision.sample_rate
        } else {
            default_rate
        };
        let notice = AudioNotice::ConcurrencyDecision(decision);
        if let Some(queue) = engine_events.as_deref_mut() {
            acacia_audio_device::notices::publish_notice_to_engine_queue(queue, &notice, rate, None, false);
        }
        notices.send(notice);
    }
}
