use super::*;

pub(super) const WIDTH: u32 = 1320;
pub(super) const HEIGHT: u32 = 860;

pub(super) fn capture(window: &MinimalSoftwareWindow, name: &str) {
    let directory = std::env::var_os("ACACIA_EDITOR_CAPTURE_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/editor-captures")
        });
    std::fs::create_dir_all(&directory).expect("create capture directory");
    window.window().request_redraw();
    let mut buffer = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::new(WIDTH, HEIGHT);
    let drawn = window.draw_if_needed(|renderer| {
        renderer.render(buffer.make_mut_slice(), WIDTH as usize);
    });
    assert!(drawn, "software renderer did not draw a frame");
    image::save_buffer(
        directory.join(name),
        buffer.as_bytes(),
        WIDTH,
        HEIGHT,
        image::ColorType::Rgb8,
    )
    .expect("save capture PNG");
    let metadata = serde_json::json!({
        "artifact": name,
        "renderer": "slint-software",
        "width": WIDTH,
        "height": HEIGHT,
        "scale_factor": 1,
        "font": acacia_editor::theme::UI_FONT,
        "review": "manual",
    });
    std::fs::write(
        directory.join(name).with_extension("json"),
        serde_json::to_vec_pretty(&metadata).expect("encode capture metadata"),
    )
    .expect("save capture metadata");
}
