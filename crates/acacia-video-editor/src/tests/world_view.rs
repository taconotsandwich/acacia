use super::*;

#[test]
fn editor_viewport_installs_video_ui() {
    let mut app = App::new();
    (VIDEO_APP.0.apply)(&mut app);

    assert!(
        app.world
            .get_resource::<acacia_video::VideoState>()
            .is_some(),
        "World View must install video playback state"
    );
}
