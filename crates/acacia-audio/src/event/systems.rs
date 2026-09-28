use crate::{AudioError, AudioEvents, AudioMixer, AudioNotice, AudioState, BeatClock};
pub(crate) fn audio_snapshot_update(mut mixer: ResMut<'_, AudioMixer>) {
    let _ = mixer.update_snapshots();
}
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_ecs::Active;
use acacia_ecs::{EventWriter, Res, ResMut};
use acacia_loader::server::AssetServer;

#[allow(clippy::too_many_arguments)] // ECS parameters declare each resource and query access.
pub(crate) fn audio_event_update(
    mut events: ResMut<'_, AudioEvents>,
    mut state: ResMut<'_, AudioState>,
    mut mixer: ResMut<'_, AudioMixer>,
    mut beat: ResMut<'_, BeatClock>,
    assets: Res<'_, AssetServer>,
    mut notices: EventWriter<'_, AudioNotice>,
    listener: Option<Res<'_, crate::spatial::ListenerState>>,
    time: Option<Res<'_, acacia_app::Time>>,
    #[cfg(feature = "dimension-3d")] positions_3d: acacia_ecs::Query<
        '_,
        (acacia_core::Entity, &'static acacia_ecs::GlobalTransform3D),
        Active,
    >,
    #[cfg(feature = "dimension-2d")] positions_2d: acacia_ecs::Query<
        '_,
        (acacia_core::Entity, &'static acacia_ecs::GlobalTransform2D),
        Active,
    >,
) {
    if let Some(listener) = listener {
        events.update_spatial(
            &listener,
            time.map_or(0.0, |time| time.delta_secs()),
            |placement| match placement {
                #[cfg(feature = "dimension-3d")]
                crate::Placement::At3D(position) => Some(position),
                #[cfg(feature = "dimension-2d")]
                crate::Placement::At2D(position) => Some(position.extend(0.0)),
                #[cfg(feature = "dimension-3d")]
                crate::Placement::Attached3D(entity) => positions_3d
                    .iter()
                    .find(|(id, _)| *id == entity)
                    .map(|(_, transform)| transform.position),
                #[cfg(feature = "dimension-2d")]
                crate::Placement::Attached2D(entity) => positions_2d
                    .iter()
                    .find(|(id, _)| *id == entity)
                    .map(|(_, transform)| transform.position.extend(0.0)),
            },
        );
    }
    fn resolve<T: acacia_core::Asset>(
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
    events.update(
        &mut state,
        &mut mixer,
        &mut beat,
        |path| resolve(&assets, path),
        |path| resolve(&assets, path),
        |path| resolve(&assets, path),
    );
    for notice in events.drain_notices() {
        notices.send(notice);
    }
}
