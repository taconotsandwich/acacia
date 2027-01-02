#[cfg(all(feature = "audio", feature = "ui"))]
use crate::VideoState;
#[cfg(all(feature = "audio", feature = "ui"))]
use acacia_app::{SortLayer, SortOrder};
#[cfg(all(feature = "audio", feature = "ui"))]
use acacia_ecs::World;
#[cfg(all(feature = "audio", feature = "ui"))]
use acacia_ui_mount::systems::canvas_sync::{UICanvasBuildConfig, build_canvas_state_from_doc};
#[cfg(all(feature = "audio", feature = "ui"))]
use acacia_ui_mount::{RenderMode, UIDocumentStore};

/// Removes the file it names when it is dropped, so a test that wrote a video
/// fixture leaves nothing behind whether it passes or fails.
#[cfg(test)]
pub(crate) struct RemoveOnDrop(pub(crate) std::path::PathBuf);

#[cfg(test)]
impl Drop for RemoveOnDrop {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub(crate) fn write_temp_video(tag: &str) -> std::path::PathBuf {
    const WEBM: &[u8] = include_bytes!("../decode/fixtures/stereo_audio.webm");

    if let Some(directory) = std::env::var_os("ACACIA_BENCH_FIXTURE") {
        let path = std::path::PathBuf::from(directory).join(format!("{tag}.webm"));
        assert!(path.is_file(), "audio sync video fixture was not prepared");
        return path;
    }
    assert!(
        std::env::var_os("ACACIA_BENCH_RUN").is_none(),
        "run bench build before device audio sync"
    );
    let path = std::env::temp_dir().join(format!("acacia-video-ui-{tag}-{}.webm", acacia_core::AssetId::new()));
    std::fs::write(&path, WEBM).expect("write video fixture");
    path
}

#[cfg(all(feature = "audio", feature = "ui"))]
/// A world with a real mixer behind it, so the voice a surface holds is a voice
/// the audio engine was actually told about rather than a simulation.
pub(crate) fn audio_world(markup: &str) -> (acacia_app::App, acacia_core::Entity) {
    use acacia_app::App;
    use acacia_audio::AudioPlugin;
    use acacia_loader::AssetLoaderPlugin;

    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(AudioPlugin::without_output());
    app.add_plugin(crate::VideoPlugin);
    // A development host, reading its fixtures out of the temporary directory
    // -- see `world_with_video`.
    app.world
        .resource_mut::<VideoState>()
        .allow_filesystem_root(std::env::temp_dir());
    app.world.insert_resource(UIDocumentStore::new());

    let document = if let Some(directory) = std::env::var_os("ACACIA_BENCH_FIXTURE") {
        app.world
            .resource_mut::<VideoState>()
            .allow_filesystem_root(std::path::PathBuf::from(&directory));
        let bytes =
            std::fs::read(document_path(std::path::Path::new(&directory), markup)).expect("prepared audio sync UI");
        acacia_node::engine::node_asset(
            acacia_node::binary::read::read_binary(&bytes).expect("decode prepared audio sync UI"),
        )
    } else {
        compile_document(markup)
    };
    let entity = app.world.spawn();
    let canvas = build_canvas_state_from_doc(
        &mut app.world,
        entity,
        &document,
        None,
        UICanvasBuildConfig {
            mode: RenderMode::ScreenSpaceOverlay,
            scale_mode: acacia_ui_mount::CanvasScaleMode::ConstantPixelSize,
            target_window: acacia_core::WindowId::PRIMARY,
            sort_layer: SortLayer::new(1),
            sort_order: SortOrder::new(0),
            target_camera: None,
            world_placement: None,
            reference_resolution: [960.0, 540.0],
            screen_match_mode: acacia_ui_mount::CanvasScreenMatchMode::MatchWidthOrHeight,
            match_width_or_height: 0.5,
            pixels_per_unit: 1.0,
            world_size: [0.0, 0.0],
            depth_test: false,
            face_camera: false,
            clock: acacia_core::ClockId::REAL,
        },
    );
    app.world.resource_mut::<UIDocumentStore>().insert(entity, canvas);
    (app, entity)
}

#[cfg(all(feature = "audio", feature = "ui"))]
/// The voice this world's one surface holds, and what it was last told.
pub(crate) fn voice(world: &World) -> Option<(u32, f32, acacia_audio::AudioBusId, acacia_audio::AudioPriority)> {
    let state = world.resource::<VideoState>();
    let session = state.sessions.values().next().expect("session");
    session
        .audio
        .voice
        .map(|voice| (voice, session.audio.volume, session.audio.bus, session.audio.priority))
}

#[cfg(all(feature = "audio", feature = "ui"))]
pub(crate) fn wait_for_voice(app: &mut acacia_app::App) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        acacia_ui_mount::ui_extension_system(&mut app.world);
        if voice(&app.world).is_some() {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the soundtrack worker did not prime its cold-start ring"
        );
        std::thread::yield_now();
    }
}

#[cfg(all(feature = "audio", feature = "ui"))]
/// Command the surface these tests drive, with the same call a game makes.
pub(crate) fn control_surface(
    app: &mut acacia_app::App,
    entity: acacia_core::Entity,
    command: impl FnOnce(&mut VideoState, crate::VideoSurface) -> Result<(), crate::VideoSurfaceError>,
) {
    let surface = crate::VideoSurfaceId::authored(entity, "clip").surface();
    command(&mut app.world.resource_mut::<VideoState>(), surface).expect("surface");
}

#[cfg(all(feature = "audio", feature = "ui"))]
fn compile_document(markup: &str) -> acacia_node::NodeAsset {
    assert!(
        std::env::var_os("ACACIA_BENCH_RUN").is_none(),
        "UI fixtures must be prepared before running"
    );
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[crate::video_authoring_fragment()])
        .expect("video authoring manifest");
    acacia_ui_compiler::compile_ui_document("test/video.html", &format!("<!DOCTYPE html>{markup}"), &manifest)
        .expect("video document compiles")
}
/// The markup of a surface that plays the video at `src`.
#[cfg(feature = "benchmarks")]
pub(crate) fn device_markup(src: &str) -> String {
    format!("<div><Video id=\"clip\" src=\"{src}\" autoplay=\"true\" loop=\"true\"/></div>")
}
#[cfg(all(feature = "audio", feature = "ui"))]
fn document_path(directory: &std::path::Path, markup: &str) -> std::path::PathBuf {
    use std::hash::{Hash, Hasher};
    let mut hash = std::hash::DefaultHasher::new();
    markup.hash(&mut hash);
    directory.join(format!("{:016x}.acaciaui", hash.finish()))
}
#[cfg(feature = "benchmarks")]
pub(crate) fn prepare_audio_sync(directory: &std::path::Path) {
    assert!(std::env::var_os("ACACIA_BENCH_RUN").is_none());
    std::fs::create_dir_all(directory).unwrap();
    for tag in [
        "device-rate-mismatch",
        "device-pause-resume",
        "device-repeated-seek",
        "device-multi-minute-loop",
    ] {
        let video = format!("{tag}.webm");
        std::fs::write(
            directory.join(&video),
            include_bytes!("../decode/fixtures/stereo_audio.webm"),
        )
        .unwrap();
        let markup = device_markup(&video);
        let compiled = compile_document(&markup);
        let bytes = acacia_node::binary::write::write_binary(acacia_node::engine::node_asset_file(&compiled)).unwrap();
        std::fs::write(document_path(directory, &markup), bytes).unwrap();
    }
}
