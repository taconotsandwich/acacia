use acacia_editor::session::fixture::{FixtureBackend, play_session};

use super::*;

fn open_timeline(session: &mut EditorSession) -> String {
    let (created, path) = session.create_timeline("Shot", 8.0);
    assert!(created.is_success(), "{created:?}");
    let path = path.unwrap();
    let assets = session.snapshot().assets;
    let asset = assets.iter().find(|asset| asset.path == path).unwrap();
    assert!(session.select_asset(&asset.id).is_success());
    asset.id.clone()
}

#[test]
fn a_timeline_preview_gives_way_to_play_and_none_opens_during_it() {
    crate::initialize_editor_registry();
    let (_temp, mut session) = play_session(FixtureBackend::default());
    open_timeline(&mut session);
    session.scrub_timeline(2.0);
    assert_eq!(session.snapshot().timeline_preview.unwrap().time, 2.0);

    let preview = acacia_editor::package::scene_preview("acacia-timeline").unwrap();
    (preview.scrub)(&mut session, 2.5);
    assert_eq!(session.snapshot().timeline_preview.unwrap().time, 2.5);

    session.enter_play_mode().unwrap();
    assert!(session.preview_owners().is_empty());
    assert_eq!(session.snapshot().timeline_preview, None);
    session.scrub_timeline(3.0);
    assert!(session.preview_owners().is_empty(), "Play owns the world");

    session.exit_play_mode().unwrap();
    assert_eq!(session.snapshot().timeline_preview, None, "it needs a new scrub");
    session.scrub_timeline(3.0);
    assert_eq!(session.snapshot().timeline_preview.unwrap().time, 3.0);
}
