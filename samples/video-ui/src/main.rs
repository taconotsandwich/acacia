//! Headless demonstration of the `acacia-video` foundational slice.
//!
//! In a real windowed game you author a video surface in UI markup:
//!
//! ```html
//! <Panel class="root">
//!   <Video name="screen" src="assets/intro.gif" loop="true" autoplay="true"/>
//! </Panel>
//! ```
//!
//! and the engine decodes the GIF, uploads each frame to a GPU texture, and
//! paints it inside the `<Video>` element. This sample exercises that exact
//! path up to (but not including) the GPU upload, which needs a display:
//!
//! 1. generate a small animated GIF on disk,
//! 2. parse the same `<Video>` markup into a UI canvas,
//! 3. run `ui_video_system` (decode + reconcile + bind the surface),
//! 4. step the playback clock and print the selected frame over time.
//!
//! Run with: `cargo run -p video-ui`.

use acacia_ecs::World;
use acacia_loader::AssetServer;
use acacia_ui::systems::build_canvas_state_from_doc;
use acacia_ui::{
    parse_ui_document, CanvasScaleMode, CanvasScreenMatchMode, RenderMode, UiDocumentStore,
};
use acacia_video::{PlaybackState, VideoClipLoader, VideoState};
use image::codecs::gif::{GifEncoder, Repeat};
use image::{Delay, Frame, Rgba, RgbaImage};

/// Write a 64x64, 4-frame looping GIF (R, G, B, white at 150ms each).
fn write_demo_gif() -> std::path::PathBuf {
    let palette = [
        Rgba([220, 60, 60, 255]),
        Rgba([60, 200, 90, 255]),
        Rgba([70, 110, 230, 255]),
        Rgba([240, 240, 240, 255]),
    ];
    let mut bytes = Vec::new();
    {
        let mut encoder = GifEncoder::new(&mut bytes);
        encoder.set_repeat(Repeat::Infinite).unwrap();
        for color in palette {
            let image = RgbaImage::from_pixel(64, 64, color);
            encoder
                .encode_frame(Frame::from_parts(
                    image,
                    0,
                    0,
                    Delay::from_numer_denom_ms(150, 1),
                ))
                .unwrap();
        }
    }
    let path = std::env::temp_dir().join("acacia_video_ui_demo.gif");
    std::fs::write(&path, &bytes).expect("write demo gif");
    path
}

fn main() {
    let gif = write_demo_gif();
    let src = gif.to_string_lossy().to_string();
    println!("Generated demo clip: {src}");

    // The same markup a game would author for an on-screen video surface.
    let markup = format!(
        "<Panel name=\"root\"><Video name=\"screen\" src=\"{src}\" loop=\"true\" autoplay=\"true\"/></Panel>"
    );

    let mut world = World::new();
    world.insert_resource(VideoState::new());
    let mut server = AssetServer::new();
    server.register_loader(VideoClipLoader);
    world.insert_resource(server);
    world.insert_resource(UiDocumentStore::new());

    let doc = parse_ui_document(&markup);
    let canvas = build_canvas_state_from_doc(
        &doc,
        None,
        RenderMode::ScreenSpaceOverlay,
        CanvasScaleMode::ConstantPixelSize,
        acacia_window::WindowId::PRIMARY,
        0,
        None,
        None,
        [1280.0, 720.0],
        CanvasScreenMatchMode::MatchWidthOrHeight,
        0.5,
        100.0,
        [1.0, 1.0],
        false,
        false,
    );
    let entity = world.spawn();
    world
        .get_resource_mut::<UiDocumentStore>()
        .unwrap()
        .insert(entity, canvas);

    // One tick decodes the clip, creates the playback, and binds the surface.
    acacia_video::ui_video_system(&mut world);

    {
        let state = world.get_resource::<VideoState>().unwrap();
        let pb = state
            .playbacks
            .values()
            .next()
            .expect("a <Video> playback was created");
        let clip = pb.clip.get().expect("clip decoded");
        println!(
            "Loaded clip: {}x{}, {} frames, {:.2}s, {:.1} fps, state={:?}",
            clip.width,
            clip.height,
            clip.frames.len(),
            clip.duration,
            clip.frame_rate,
            pb.state,
        );
        assert_eq!(pb.state, PlaybackState::Playing);
    }

    // Step the playback clock and print which frame is on screen. (In a window
    // this is driven by `Time` each frame; here we drive it directly.)
    println!("\n  time    frame");
    let dt = 0.1;
    for _ in 0..12 {
        let state = world.get_resource_mut::<VideoState>().unwrap();
        let pb = state.playbacks.values_mut().next().unwrap();
        let clip = pb.clip.get().unwrap();
        pb.advance(dt, &clip);
        println!("  {:>4.1}s   #{}", pb.clock, pb.current_index);
    }

    let _ = std::fs::remove_file(&gif);
    println!(
        "\nDone. In a windowed app the active frame is uploaded to the UI image slot each frame."
    );
}
