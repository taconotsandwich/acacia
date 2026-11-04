//! What the preview does when the session around it changes. How it plays is tested
//! with the player.

use super::*;
use crate::presentation::sprite_preview::tests::panel;

#[test]
fn entering_play_pauses_the_preview_and_leaving_the_project_ends_it() {
    let view = panel(&[0.1], "0", "forward");
    let mut player = FollowingPlayer::new(&view);
    player.get_mut().play();
    let mut preview = SpriteClipPreview {
        asset_id: "clip".to_string(),
        player,
    };
    let mut session = EditorSession::default();
    assert!(matches!(
        preview.on_event(PreviewEvent::PlayEntered, &mut session),
        PreviewDisposition::Keep
    ));
    assert!(!preview.player.get_mut().is_playing());
    assert!(matches!(
        preview.on_event(PreviewEvent::ProjectSwitched, &mut session),
        PreviewDisposition::TearDown
    ));
}
