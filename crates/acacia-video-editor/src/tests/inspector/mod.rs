use acacia_editor::package::AssetKindProvider;
use image::codecs::gif::{GifEncoder, Repeat};
use image::{Delay, Frame, Rgba, RgbaImage};

/// A 4x4 two-frame GIF, the smallest clip the importer accepts.
fn tiny_gif_bytes() -> Vec<u8> {
    let mut bytes = Vec::new();
    {
        let mut encoder = GifEncoder::new(&mut bytes);
        encoder.set_repeat(Repeat::Infinite).unwrap();
        for color in [Rgba([10, 20, 30, 255]), Rgba([200, 100, 50, 255])] {
            let image = RgbaImage::from_pixel(4, 4, color);
            let frame = Frame::from_parts(image, 0, 0, Delay::from_numer_denom_ms(100, 1));
            encoder.encode_frame(frame).unwrap();
        }
    }
    bytes
}

#[test]
fn video_clip_asset_exposes_read_only_preview_metadata() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path();
    let source_dir = project_dir.join("assets/videos");
    std::fs::create_dir_all(&source_dir).unwrap();
    std::fs::write(source_dir.join("clip.gif"), tiny_gif_bytes()).unwrap();

    crate::initialize_editor_registry();
    let provider = acacia_editor_protocol::editor_registry()
        .entries::<AssetKindProvider>()
        .iter()
        .find(|provider| provider.package == "acacia-video")
        .expect("the video asset kind");
    let fields = (provider.inspector_fields)(
        project_dir,
        "assets/videos/clip.gif",
        "acacia.video.videoclip",
    );
    let row = |name: &str| {
        fields
            .iter()
            .find(|field| field.group == "Video Preview" && field.name == name)
            .unwrap_or_else(|| panic!("missing Video Preview/{name} row"))
    };

    assert_eq!(row("Status").value, "Ready");
    assert_eq!(row("Codec").value, "gif");
    assert!(row("Container").value.contains("gif"));
    assert_eq!(row("Resolution").value, "4 x 4");
    assert!(matches!(row("Frames").value.as_str(), "2" | "Unknown"));
    assert_eq!(row("Audio").value, "No");
    assert!(fields.iter().all(|field| !field.editable));
}
