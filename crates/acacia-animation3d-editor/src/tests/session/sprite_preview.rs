//! What the preview does when the session around it changes. How it plays is tested
//! with the player.

use super::*;
use crate::presentation::sprite_preview::tests::panel;

#[test]
fn play_and_leaving_the_project_end_the_preview_and_an_asset_change_is_followed() {
    crate::initialize_editor_registry();
    let view = panel(&[0.1], "0", "forward");
    let mut preview = SpriteClipPreview {
        asset_id: "clip".to_string(),
        player: FollowingPlayer::new(AssetId::new(), &view),
    };
    let mut session = EditorSession::default();
    for event in [PreviewEvent::AssetReplaced, PreviewEvent::DocumentClosed] {
        assert!(matches!(
            preview.on_event(event, &mut session),
            PreviewDisposition::Keep
        ));
    }
    for event in [
        PreviewEvent::PlayEntered,
        PreviewEvent::PlayExited,
        PreviewEvent::ProjectSwitched,
    ] {
        assert!(matches!(
            preview.on_event(event, &mut session),
            PreviewDisposition::TearDown
        ));
    }
}
