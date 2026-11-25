use super::provider;
use acacia_animation2d::{AnimationPlugin2D, Animator2D, SpriteAnimationClip};
use acacia_app::{App, MinimalPlugins};
use acacia_binary::typed_payload;
use acacia_core::AssetId;
use acacia_core::playback::{PLAYBACK_HISTORY_PAYLOAD, PlaybackHistoryEntry};
use acacia_core::playback::{
    PLAYBACK_ROWS_PAYLOAD, PlaybackHandle, PlaybackHistoryEvent, PlaybackOwner, PlaybackRow,
    SPRITE_PLAYBACK_INSPECTION_DOMAIN,
};
use acacia_ecs::{Entity, FrameExecution, World};
use acacia_editor_play::InspectionRecord;
use acacia_editor_runtime::InspectionProvider;
use acacia_loader::Handle;
use uuid::Uuid;
fn session(provider: &dyn InspectionProvider) -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.add_plugin(AnimationPlugin2D);
    provider.prepare(&mut app);
    app
}
/// The record answered for `entity`, under the id the recorder gave it.
fn record_of<'a>(
    app: &App,
    records: &'a [InspectionRecord],
    entity: Entity,
) -> &'a InspectionRecord {
    let id = app
        .world
        .get_entity_id(entity)
        .expect("the recorder named it");
    records
        .iter()
        .find(|record| record.identity.entity == id)
        .unwrap_or_else(|| panic!("no record for {id}"))
}

fn history(records: &[InspectionRecord]) -> Vec<PlaybackHistoryEntry> {
    let last = records.last().expect("every answer ends with the history");
    assert_eq!(last.identity.entity, Uuid::nil());
    assert_eq!(last.identity.graph_revision, None);
    typed_payload::decode(PLAYBACK_HISTORY_PAYLOAD, &last.payload).unwrap()
}

#[test]
fn a_session_not_prepared_for_inspection_has_nothing_to_report() {
    let world = World::new();
    assert_eq!(
        provider(SPRITE_PLAYBACK_INSPECTION_DOMAIN).capture(&world, &[]),
        Ok(Vec::new())
    );
}
#[test]
fn a_sprite_animator_reads_as_its_rows_and_its_start_reaches_the_history() {
    let sprites = provider(SPRITE_PLAYBACK_INSPECTION_DOMAIN);
    let mut app = session(&*sprites);
    let clip = Handle::<SpriteAnimationClip>::new(AssetId::new());
    let clip_id = clip.id();
    let entity = app.world.spawn();
    app.world.add_component(entity, Animator2D::new(clip));
    app.run_frame(FrameExecution::UpdateOnly);

    let records = sprites.capture(&app.world, &[]).unwrap();
    assert_eq!(records.len(), 2, "one for the animator and the history");

    let record = record_of(&app, &records, entity);
    assert_eq!(record.identity.graph_revision, None);
    let rows: Vec<PlaybackRow> =
        typed_payload::decode(PLAYBACK_ROWS_PAYLOAD, &record.payload).unwrap();
    let [row] = rows.as_slice() else {
        panic!("one row, not {rows:?}");
    };
    assert_eq!(row.handle, PlaybackHandle::INVALID);
    assert_eq!(row.asset, Some(clip_id));

    let history = history(&records);
    let [entry] = history.as_slice() else {
        panic!("one entry, not {history:?}");
    };
    assert_eq!(entry.entity, record.identity.entity);
    assert_eq!(
        entry.event,
        PlaybackHistoryEvent::Started {
            handle: PlaybackHandle::INVALID,
            owner: PlaybackOwner::NONE,
            asset: Some(clip_id),
        }
    );
}
