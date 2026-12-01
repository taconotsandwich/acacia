use std::path::Path;

use acacia_animation2d::{AnimationPlugin2D, Animator2D, SpriteAnimationClip};
use acacia_binary::typed_payload;
use acacia_core::AssetId;
use acacia_core::playback::{
    PLAYBACK_HISTORY_PAYLOAD, PLAYBACK_ROWS_PAYLOAD, PlaybackHistoryEntry, PlaybackRow,
    SPRITE_PLAYBACK_INSPECTION_DOMAIN,
};
use acacia_editor_play::PlayModeBackend;
use acacia_editor_play::backend_contract::minimal_world;
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_inspection::{InspectionRegistry, InspectionRequest, InspectionTransport};
use acacia_loader::Handle;

#[test]
fn the_image_links_its_package_inspection_provider() {
    let domains: Vec<String> = InspectionRegistry::from_linked()
        .domains()
        .into_iter()
        .map(str::to_owned)
        .collect();
    assert!(
        domains.iter().any(|domain| domain == SPRITE_PLAYBACK_INSPECTION_DOMAIN),
        "expected {SPRITE_PLAYBACK_INSPECTION_DOMAIN} in linked providers, got {domains:?}"
    );
}

#[test]
fn editor_play_consumes_runtime_sprite_provider_through_transport_port() {
    initialize_editor_registry();
    let _ = acacia_animation2d::inspection::sprite_inspection_provider();
    let mut backend = RuntimePlayBackend::new(&[]).with_linked_inspection_providers();
    backend
        .enter(&minimal_world(), Path::new("."))
        .expect("enter play session");
    let play_session = backend.play_session_mut().expect("active play session");
    play_session.app_mut().add_plugin(AnimationPlugin2D);
    let clip = Handle::<SpriteAnimationClip>::new(AssetId::new());
    let entity = play_session.world_mut().spawn();
    let entity_id = play_session.world_mut().assign_id(entity);
    play_session.world_mut().add_component(entity, Animator2D::new(clip));
    backend.step(1).expect("step play session");

    let session_id = InspectionTransport::session(&backend).expect("active inspection session");
    let snapshot = InspectionTransport::capture(
        &mut backend,
        InspectionRequest {
            session: session_id,
            domain: SPRITE_PLAYBACK_INSPECTION_DOMAIN.to_owned(),
            query: Vec::new(),
        },
    )
    .expect("capture sprite playback through InspectionTransport");
    assert_eq!(snapshot.session, session_id);

    let animator = snapshot
        .records
        .iter()
        .find(|record| record.identity.entity == entity_id)
        .expect("sprite record for entity");
    let rows: Vec<PlaybackRow> = typed_payload::decode(PLAYBACK_ROWS_PAYLOAD, &animator.payload).unwrap();
    assert_eq!(rows.len(), 1);
    let history_record = snapshot.records.last().expect("history record");
    let history: Vec<PlaybackHistoryEntry> =
        typed_payload::decode(PLAYBACK_HISTORY_PAYLOAD, &history_record.payload).unwrap();
    assert!(!history.is_empty());
    backend.exit().expect("exit play session");
}

fn initialize_editor_registry() {
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let mut registry = acacia_editor_protocol::EditorRegistry::default();
        acacia_animation2d_editor::register(&mut registry);
        acacia_editor_protocol::install_editor_registry(registry);
    });
}
