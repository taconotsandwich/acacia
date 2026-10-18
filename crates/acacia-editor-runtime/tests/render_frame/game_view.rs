//! Play in the editor shows the game the play child draws: the Game View's
//! capture, read from the ring the child presents into, is the frame the
//! built player renders of the same world, byte for byte, and so is the
//! frame a RenderFrame in Play answers with. The ring leaves no file behind
//! once the child maps it.

use std::path::{Path, PathBuf};

use acacia_editor::play::PlayViewport;
use acacia_editor::session::EditorSession;
use acacia_editor::state::EditorState;
use acacia_editor_host::render_coordinator::{RenderCoordinator, VisibleRenderers};
use acacia_editor_host::viewport_contract::ViewportRenderer;
use acacia_editor_play::frame_ring::ring_directory;
use acacia_editor_play::ipc_backend::CHILD_PATH_VAR;
use acacia_editor_play::PlayChild;
use acacia_gpu::GpuDevice;
use acacia_gpu_test_support::gpu_or_skip;
use acacia_node::NodeFile;

use super::one_render_at_a_time;
use super::player_parity::{
    assert_same_frame, parity_world, render_in_built_player, settle, stage_project, HEIGHT, WIDTH,
};

#[test]
fn the_game_view_in_play_shows_the_frame_the_built_player_renders() {
    let _guard = one_render_at_a_time();
    let temp = tempfile::tempdir().expect("tempdir");
    let Some(parity) = stage_parity(temp.path()) else {
        return;
    };

    let shown = parity.play_in_editor(|_, shown| shown);

    assert_same_frame("the Game View's capture", &shown, &parity.rendered);
}

#[test]
fn render_frame_in_play_answers_with_the_frame_the_game_view_shows() {
    let _guard = one_render_at_a_time();
    let temp = tempfile::tempdir().expect("tempdir");
    let Some(parity) = stage_parity(temp.path()) else {
        return;
    };
    let output = temp.path().join("frame.png");

    let (answered, refused) = parity.play_in_editor(|session, _| {
        let frame = session
            .render_play_frame(&output, WIDTH, HEIGHT)
            .unwrap_or_else(|error| panic!("render a frame in play: {error}"));
        assert_eq!((frame.width, frame.height), (WIDTH, HEIGHT));
        let answered = image::open(&output)
            .expect("open the frame")
            .to_rgba8()
            .into_raw();
        (
            answered,
            session.render_play_frame(&output, WIDTH * 2, HEIGHT),
        )
    });

    assert_same_frame(
        "the frame RenderFrame wrote in play",
        &answered,
        &parity.rendered,
    );
    let refused = refused.expect_err("Play draws no frame at another size than the Game View's");
    assert!(
        refused.contains(&format!("{WIDTH}x{HEIGHT}")),
        "the refusal names the size Play draws at: {refused}"
    );
}

/// The parity project staged for Play, the frame the built player renders
/// of it, and a device for the editor's renderers.
struct Parity {
    world: NodeFile,
    project: PathBuf,
    rendered: Vec<u8>,
    gpu: GpuDevice,
}

/// The parity project staged for Play, or None on a machine with no
/// adapter.
fn stage_parity(temp: &Path) -> Option<Parity> {
    let world = parity_world();
    let (project, assets) = stage_project(temp);
    let rendered = render_in_built_player(&world, &project, &assets, &temp.join("data"))?;
    let config = acacia_gpu::test_helpers::gpu_test_graphics_config();
    let gpu = gpu_or_skip(GpuDevice::new_with_config(&config))?;
    assert!(
        std::env::var_os(CHILD_PATH_VAR).is_some(),
        "{CHILD_PATH_VAR} is unset. Build the play child and name it:\n\
         cargo run -p acacia-dev -- fixture play-child\n\
         export {CHILD_PATH_VAR}=$PWD/target/acacia-dev/play-child-fixture/debug/acacia-play-child"
    );
    Some(Parity {
        world,
        project,
        rendered,
        gpu,
    })
}

impl Parity {
    /// Open the project in an editor whose Game View renders on the parity
    /// device, enter Play with the play child the editor spawns, capture the
    /// Game View as the editor's ticks step Play until the frame settles,
    /// and hand the session and that frame to `then` before Play stops.
    fn play_in_editor<T>(&self, then: impl FnOnce(&mut EditorSession, Vec<u8>) -> T) -> T {
        let mut state = EditorState::default();
        let root = self.project.to_str().expect("the project path is UTF-8");
        state.set_project("PlayerParity", root, "");
        state.load_world_document("assets/worlds/parity.acacia", self.world.clone());
        let mut session = EditorSession::from_state(state);
        session
            .install_play_backend(PlayChild::new())
            .expect("install the play child");
        let renderer = || ViewportRenderer::new_with_gpu(1, 1, self.gpu.clone());
        let render = RenderCoordinator::new(
            VisibleRenderers {
                viewport: renderer(),
                asset_preview: renderer(),
                game_view: renderer(),
            },
            0,
        );
        session
            .set_play_viewport(PlayViewport {
                width: WIDTH,
                height: HEIGHT,
                ..PlayViewport::default()
            })
            .expect("size the Game View");
        session
            .enter_play_mode()
            .unwrap_or_else(|error| panic!("enter play: {error}"));
        assert_eq!(
            ring_files(),
            Vec::<PathBuf>::new(),
            "a ring's file outlived the play child mapping it"
        );

        let shown = settle("the Game View", || {
            session.step_play_mode(1).expect("step play");
            assert!(
                session.play_frames().is_some(),
                "the play child presents no frames of its own"
            );
            let (pixels, width, height) = render
                .capture_session_game_view(&mut session, Some(WIDTH), Some(HEIGHT))
                .unwrap_or_else(|error| panic!("capture the Game View: {error}"));
            assert_eq!((width, height), (WIDTH, HEIGHT));
            pixels
        });
        let result = then(&mut session, shown);
        session.exit_play_mode().expect("exit play");
        render.shutdown();
        result
    }
}

/// The ring files this editor process has in the directory it makes rings in.
fn ring_files() -> Vec<PathBuf> {
    let prefix = format!("play-frames-{}-", std::process::id());
    let Ok(entries) = std::fs::read_dir(ring_directory()) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(&prefix))
        })
        .collect()
}
