use super::*;
use acacia_editor::package::thumbnail_decoder;

#[test]
fn is_video_asset_matches_kind_and_container_extensions() {
    assert!(is_video_asset("acacia.video.videoclip", "videos/intro.avi"));
    assert!(is_video_asset(
        "acacia.video.videoclip",
        "videos/intro.cache"
    ));
    assert!(is_video_asset("Unknown", "clips/loop.GIF"));
    assert!(is_video_asset("Unknown", "footage/scene.avi"));
    assert!(is_video_asset("Unknown", "footage/scene.MP4"));
    assert!(is_video_asset("Unknown", "footage/scene.mkv"));
    assert!(!is_video_asset("acacia.image.texture", "textures/hero.png"));
    assert!(!is_video_asset("acacia.mesh.mesh", "model.glb#mesh/Main"));
}

/// A single-frame GIF, larger than the asset browser's thumbnail box, so the
/// poster is told apart from the box it is fit into.
fn poster_gif() -> Vec<u8> {
    use image::codecs::gif::{GifEncoder, Repeat};
    use image::{Delay, Frame, Rgba};
    let mut bytes = Vec::new();
    {
        let mut encoder = GifEncoder::new(&mut bytes);
        encoder.set_repeat(Repeat::Infinite).unwrap();
        let image = RgbaImage::from_pixel(128, 64, Rgba([200, 100, 50, 255]));
        let frame = Frame::from_parts(image, 0, 0, Delay::from_numer_denom_ms(100, 1));
        encoder.encode_frame(frame).unwrap();
    }
    bytes
}

#[test]
fn decodes_a_video_poster_frame_at_full_size() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    let source = project.path().join("intro.gif");
    std::fs::write(&source, poster_gif()).unwrap();

    let decoder = thumbnail_decoder("acacia.video.videoclip", "videos/intro.gif")
        .expect("the video poster decoder");
    assert_eq!(decoder.package, "acacia-video");
    let poster = (decoder.decode)(&source).expect("a poster frame");
    // The whole frame: the asset browser fits it into its thumbnail box.
    assert_eq!((poster.width(), poster.height()), (128, 64));
}

#[test]
fn a_missing_video_source_has_no_poster() {
    let project = tempfile::tempdir().unwrap();
    assert!(decode_video_poster(&project.path().join("gone.avi")).is_none());
}
