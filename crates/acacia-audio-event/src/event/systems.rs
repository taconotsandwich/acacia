use crate::AudioEvents;
use acacia_audio_clock::BeatClock;
use acacia_audio_core::AudioError;
use acacia_audio_device::notices::{
    AudioBarEvent, AudioBeatEvent, AudioEventStoppedNotice, AudioMarkerNotice, AudioProgrammerRequest,
    AudioSubdivisionEvent, EngineQueueNotice, PendingNotice,
};
use acacia_audio_device::{Audio, AudioConcurrencyDecision, AudioMixer, AudioState};
pub(crate) fn audio_snapshot_update(mut mixer: ResMut<'_, AudioMixer>) {
    let _ = mixer.update_snapshots();
}
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_ecs::Active;
use acacia_ecs::{EventWriter, Res, ResMut};
use acacia_loader::server::AssetServer;

/// The writers of every event type an `AudioEvents` update raises, one per
/// kind of [`PendingNotice`].
pub(crate) type NoticeWriters<'w> = (
    EventWriter<'w, AudioConcurrencyDecision>,
    EventWriter<'w, AudioMarkerNotice>,
    EventWriter<'w, AudioBeatEvent>,
    EventWriter<'w, AudioBarEvent>,
    EventWriter<'w, AudioSubdivisionEvent>,
    EventWriter<'w, AudioProgrammerRequest>,
    EventWriter<'w, AudioEventStoppedNotice>,
);

/// The writers of the events an `AudioEvents` update raises for scripts.
#[cfg(feature = "native-scripts")]
pub(crate) type ScriptNoticeWriters<'w> = (
    EventWriter<'w, crate::engine::AudioMarkerCrossed>,
    EventWriter<'w, crate::AudioEventStopped>,
);

/// Sends the script form of `notice`, when it has one.
#[cfg(feature = "native-scripts")]
pub(crate) fn send_script_notice(events: &AudioEvents, writers: &mut ScriptNoticeWriters<'_>, notice: &PendingNotice) {
    match events.script_notice(notice) {
        Some(super::script_audio::ScriptNotice::Marker(crossed)) => writers.0.send(crossed),
        Some(super::script_audio::ScriptNotice::Stopped(stopped)) => writers.1.send(stopped),
        None => {}
    }
}

/// Sends `notice` as the event of its own type.
pub(crate) fn send_notice(writers: &mut NoticeWriters<'_>, notice: PendingNotice) {
    let (decisions, markers, beats, bars, subdivisions, requests, stops) = writers;
    match notice {
        PendingNotice::ConcurrencyDecision(decision) => decisions.send(decision),
        PendingNotice::Marker(marker) => markers.send(marker),
        PendingNotice::Beat(beat) => beats.send(beat),
        PendingNotice::Bar(bar) => bars.send(bar),
        PendingNotice::Subdivision(subdivision) => subdivisions.send(subdivision),
        PendingNotice::ProgrammerRequest(request) => requests.send(request),
        PendingNotice::EventStopped(stopped) => stops.send(stopped),
    }
}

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
    mut notices: NoticeWriters<'_>,
    #[cfg(feature = "native-scripts")] mut script_notices: ScriptNoticeWriters<'_>,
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
        #[cfg(feature = "native-scripts")]
        send_script_notice(&events, &mut script_notices, &notice);
        send_notice(&mut notices, notice);
    }
}

pub(crate) fn audio_concurrency_flush(
    mut audio: Option<ResMut<'_, Audio>>,
    mut decisions: EventWriter<'_, AudioConcurrencyDecision>,
    mut engine_events: Option<ResMut<'_, acacia_events::EngineEventQueue>>,
) {
    let Some(audio) = audio.as_deref_mut() else {
        return;
    };
    let state = AudioState::of_mut(audio);
    for decision in state.drain_concurrency_notices() {
        if let Some(queue) = engine_events.as_deref_mut() {
            decision.publish(queue);
        }
        decisions.send(decision);
    }
}
