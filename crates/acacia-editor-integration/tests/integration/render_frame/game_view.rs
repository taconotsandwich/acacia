//! Play in the editor shows the game the play child draws: the Game View's
//! capture, read from the ring the child presents into, is the frame the
//! built player renders of the same world, byte for byte, whether the child
//! copies its frames into textures the Game View shares or reads them back
//! into memory, and so is the frame a RenderFrame in Play answers with. The ring leaves no file behind
//! once the child maps it. Paused, the Game View redraws the current frame at
//! a new size or scale, as a resize or a capture asks, and the game stays on
//! the frame it was paused on.

use std::path::{Path, PathBuf};

use acacia_editor::play::PlayViewport;
use acacia_editor::session::{EditorSession, SessionPlayError};
use acacia_editor::state::EditorState;
use acacia_editor_host::render_coordinator::{RenderCoordinator, VisibleRenderers};
use acacia_editor_play::frame_ring::{FrameRing, FrameStorage, ring_directory};
use acacia_editor_play::ipc_backend::CHILD_PATH_VAR;
use acacia_editor_play::{PlayChild, PlayError};
use acacia_editor_protocol::{EditorHostRequest, EditorHostValue};
use acacia_gpu::GpuDevice;
use acacia_gpu_test_support::gpu_or_skip;
use acacia_node::NodeFile;
use acacia_rendering_editor::viewport::ViewportRenderer;

use super::player_parity::{
    HEIGHT, ImportedAsset, WIDTH, assert_same_frame, parity_world, render_in_built_player, settle, shows_the_fixture,
    stage_project,
};
use super::{one_render_at_a_time, shares_textures};

#[test]
fn the_game_view_in_play_shows_the_frame_the_built_player_renders() {
    let _guard = one_render_at_a_time();
    let temp = tempfile::tempdir().expect("tempdir");
    let Some(parity) = stage_parity(temp.path()) else {
        return;
    };

    let shown = parity.play_in_editor(|_, _, shown| shown);

    assert_same_frame("the Game View's capture", &shown, &parity.rendered);
}

#[test]
fn inspector_edits_in_play_reach_the_frame_the_game_view_shows() {
    assert_inspector_edit_reaches_frame(
        EditorHostRequest::new("Acacia.Editor.World.WorldInspector.SetComponentField")
            .with_argument("component", "Camera2D".into())
            .with_argument("field", "Zoom".into())
            .with_argument("value", "2.0".into()),
    );
}

#[test]
fn typed_inspector_edits_in_play_reach_the_frame_the_game_view_shows() {
    assert_inspector_edit_reaches_frame(
        EditorHostRequest::new("Acacia.Editor.Inspection.Inspector.SetValue")
            .with_argument("componentType", "Camera2D".into())
            .with_argument("path", "Zoom".into())
            .with_argument(
                "value",
                EditorHostValue::Object(std::collections::BTreeMap::from([
                    ("kind".to_string(), "Value".into()),
                    (
                        "value".to_string(),
                        EditorHostValue::Object(std::collections::BTreeMap::from([(
                            "float".to_string(),
                            EditorHostValue::F64(2.0),
                        )])),
                    ),
                ])),
            ),
    );
}

fn assert_inspector_edit_reaches_frame(request: EditorHostRequest) {
    let _guard = one_render_at_a_time();
    let temp = tempfile::tempdir().expect("tempdir");
    let Some(parity) = stage_parity(temp.path()) else {
        return;
    };
    let mut edited_world = parity.world.clone();
    edited_world.nodes[0]
        .components
        .get_mut("Camera2D")
        .expect("camera component")
        .as_table_mut()
        .expect("camera fields")
        .insert("Zoom".into(), acacia_binary::Value::Float(2.0));
    let Some(edited_player) = render_in_built_player(
        &edited_world,
        &parity.project,
        &parity.assets,
        &temp.path().join("edited-data"),
        (WIDTH, HEIGHT),
        shows_the_fixture,
    ) else {
        return;
    };
    assert!(
        edited_player != parity.rendered,
        "the edited player fixture changed no pixels"
    );
    let shown = parity.play_in_editor(|session, render, _| {
        let response = acacia_editor::host::EditorHost::new().dispatch(
            session,
            request.with_argument("node", parity.world.nodes[0].id.to_string().into()),
        );
        assert!(response.is_success(), "Inspector edit: {response:?}");
        let console = session.snapshot().console_entries;
        assert!(
            !console
                .iter()
                .any(|entry| entry.message.starts_with("Live edit skipped:")),
            "Inspector live edit: {console:?}"
        );
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        loop {
            session.step_play_mode(1).expect("step after Inspector edit");
            let pixels = render
                .capture_session_game_view(session, Some(WIDTH), Some(HEIGHT))
                .expect("capture the edited Game View")
                .0;
            if pixels != parity.rendered || std::time::Instant::now() >= deadline {
                break pixels;
            }
            std::thread::yield_now();
        }
    });
    assert!(shown != parity.rendered, "the Inspector edit changed no pixels");
    assert_same_frame("the edited Game View", &shown, &edited_player);
}

#[test]
fn the_game_view_in_play_through_memory_shows_the_frame_the_built_player_renders() {
    let _guard = one_render_at_a_time();
    let temp = tempfile::tempdir().expect("tempdir");
    let Some(parity) = stage_parity(temp.path()) else {
        return;
    };

    let shown = parity.play_in_editor_through(FrameStorage::Memory, |_, _, shown| shown);

    assert_same_frame("the Game View's capture through memory", &shown, &parity.rendered);
}

#[test]
fn render_frame_in_play_answers_with_the_frame_the_game_view_shows() {
    let _guard = one_render_at_a_time();
    let temp = tempfile::tempdir().expect("tempdir");
    let Some(parity) = stage_parity(temp.path()) else {
        return;
    };
    let output = temp.path().join("frame.png");

    let (answered, refused) = parity.play_in_editor(|session, _, _| {
        let frame = session
            .render_play_frame(&output, WIDTH, HEIGHT)
            .unwrap_or_else(|error| panic!("render a frame in play: {error}"));
        assert_eq!((frame.width, frame.height), (WIDTH, HEIGHT));
        let answered = image::open(&output).expect("open the frame").to_rgba8().into_raw();
        (answered, session.render_play_frame(&output, WIDTH * 2, HEIGHT))
    });

    assert_same_frame("the frame RenderFrame wrote in play", &answered, &parity.rendered);
    let refused = refused.expect_err("Play draws no frame at another size than the Game View's");
    let SessionPlayError::RenderFailed(play) = &refused else {
        panic!("a frame at another size is a refused render: {refused}");
    };
    let PlayError::Backend(message) = play.as_ref() else {
        panic!("the play child refuses the size: {play}");
    };
    assert!(
        message.contains(&format!("{WIDTH}x{HEIGHT}")),
        "the refusal names the size Play draws at: {message}"
    );
}

#[test]
fn a_paused_game_view_redraws_at_a_new_size_or_scale_without_advancing_the_game() {
    let _guard = one_render_at_a_time();
    let temp = tempfile::tempdir().expect("tempdir");
    let Some(parity) = stage_parity(temp.path()) else {
        return;
    };

    parity.play_in_editor(|session, _, _| {
        session.pause_play_mode().expect("pause play");
        let paused = frame_now(session);
        for (width, height, scale_factor) in [(WIDTH * 2, HEIGHT, 1.0), (WIDTH * 2, HEIGHT, 2.0)] {
            session
                .set_play_viewport(PlayViewport {
                    width,
                    height,
                    scale_factor,
                    ..session.play_viewport()
                })
                .expect("resize the Game View");
            let ring = session.play_frames().expect("the play child presents its frames");
            assert_eq!((ring.width(), ring.height()), (width, height));
            assert!(
                ring.newest_sequence() > 0,
                "the paused Game View shows no frame at {width}x{height} @ {scale_factor}"
            );
        }
        assert_eq!(frame_now(session), paused, "a paused resize advanced the game");
    });
}

#[test]
fn a_paused_game_view_capture_at_a_new_size_leaves_the_game_on_its_frame() {
    let _guard = one_render_at_a_time();
    let temp = tempfile::tempdir().expect("tempdir");
    let Some(parity) = stage_parity(temp.path()) else {
        return;
    };

    let wide = (WIDTH * 2, HEIGHT);
    let Some(rendered_wide) = parity.render_in_built_player(&temp.path().join("data-wide"), wide) else {
        return;
    };

    let (resized, restored, advanced) = parity.play_in_editor(|session, render, _| {
        session.pause_play_mode().expect("pause play");
        let paused = frame_now(session);
        let mut capture = |width, height| {
            let (pixels, captured_width, captured_height) = render
                .capture_session_game_view(session, Some(width), Some(height))
                .unwrap_or_else(|error| panic!("capture the paused Game View: {error}"));
            assert_eq!((captured_width, captured_height), (width, height));
            pixels
        };
        let resized = capture(wide.0, wide.1);
        let restored = capture(WIDTH, HEIGHT);
        (resized, restored, frame_now(session) - paused)
    });

    assert_eq!(advanced, 0, "a paused capture advanced the game");
    assert_same_frame("the paused Game View's capture at a new size", &resized, &rendered_wide);
    assert_same_frame(
        "the paused Game View's capture at its own size again",
        &restored,
        &parity.rendered,
    );
}

/// The frame the game is on, as the play child reports it.
fn frame_now(session: &mut EditorSession) -> u64 {
    session.step_play_mode(0).expect("ask Play for its frame");
    session.play_status().frame
}

/// A project staged for Play, the frame the built player renders of its
/// world, what that frame shows, and a device for the editor's renderers.
pub(super) struct Parity {
    world: NodeFile,
    project: PathBuf,
    assets: Vec<ImportedAsset>,
    pub(super) rendered: Vec<u8>,
    shows: fn(&[u8]) -> bool,
    gpu: GpuDevice,
}

/// The parity project staged for Play, or None on a machine with no
/// adapter.
fn stage_parity(temp: &Path) -> Option<Parity> {
    let config = super::graphics_config();
    let gpu = gpu_or_skip(GpuDevice::new_with_config(&config))?;
    Parity::stage(temp, gpu, parity_world(), stage_project(temp), shows_the_fixture)
}

impl Parity {
    /// `world` in the `staged` project under `temp`, ready for Play on the
    /// editor's `gpu` once the built player has rendered a frame that
    /// `shows` it, or None on a machine with no adapter.
    pub(super) fn stage(
        temp: &Path,
        gpu: GpuDevice,
        world: NodeFile,
        (project, assets): (PathBuf, Vec<ImportedAsset>),
        shows: fn(&[u8]) -> bool,
    ) -> Option<Self> {
        let rendered = render_in_built_player(&world, &project, &assets, &temp.join("data"), (WIDTH, HEIGHT), shows)?;
        assert!(
            std::env::var_os(CHILD_PATH_VAR).is_some(),
            "{CHILD_PATH_VAR} is unset. Build the play child and name it:\n\
             cargo run -p acacia-dev-fixtures -- fixture play-child\n\
             export {CHILD_PATH_VAR}=$PWD/target/acacia-dev/play-child-fixture/debug/acacia-play-child"
        );
        Some(Self {
            world,
            project,
            assets,
            rendered,
            shows,
            gpu,
        })
    }

    /// The frame the built player renders of the staged world at `size`,
    /// booted from runtime data in `data`.
    fn render_in_built_player(&self, data: &Path, size: (u32, u32)) -> Option<Vec<u8>> {
        render_in_built_player(&self.world, &self.project, &self.assets, data, size, self.shows)
    }

    /// [`Self::play_in_editor_through`] the textures the Game View shares,
    /// as the editor plays.
    pub(super) fn play_in_editor<T>(
        &self,
        then: impl FnOnce(&mut EditorSession, &RenderCoordinator, Vec<u8>) -> T,
    ) -> T {
        self.play_in_editor_through(FrameStorage::Gpu, then)
    }

    /// Open the project in an editor whose Game View renders on the parity
    /// device, enter Play with the play child the editor spawns, presenting
    /// through `storage` wherever the device shares textures, capture the
    /// Game View as the editor's ticks step Play until the frame settles,
    /// and hand the session, the editor's renderers and that frame to `then`
    /// before Play stops.
    pub(super) fn play_in_editor_through<T>(
        &self,
        storage: FrameStorage,
        then: impl FnOnce(&mut EditorSession, &RenderCoordinator, Vec<u8>) -> T,
    ) -> T {
        crate::initialize_editor_registry();
        let mut state = EditorState::default();
        let root = self.project.to_str().expect("the project path is UTF-8");
        state.set_project("PlayerParity", root, "");
        state
            .load_world_document("assets/worlds/parity.acacia", self.world.clone())
            .expect("the parity world is a v1 node file");
        state.set_component_manifest(
            acacia_editor_manifest::build_project_component_manifest(&self.project)
                .expect("the project's component descriptors"),
        );
        let mut session = EditorSession::from_state(state);
        session
            .install_play_backend(PlayChild::new())
            .expect("install the play child");
        let renderer = || ViewportRenderer::new_with_gpu(1, 1, self.gpu.clone());
        let game_view = renderer();
        // As the editor does, the session takes the Game View's exporter.
        if storage == FrameStorage::Gpu {
            session.set_play_frame_exporter(
                game_view
                    .frame_slot_exporter()
                    .expect("the Game View makes textures to share"),
            );
        }
        let render = RenderCoordinator::new(
            Some(VisibleRenderers {
                viewport: Box::new(renderer()),
                asset_preview: Box::new(renderer()),
                game_view: Box::new(game_view),
            }),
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
        let expected = match storage {
            FrameStorage::Gpu if shares_textures(&self.gpu) => FrameStorage::Gpu,
            _ => FrameStorage::Memory,
        };
        assert_eq!(
            session.play_frames().map(FrameRing::storage),
            Some(expected),
            "Play presents through {expected:?}"
        );

        let shown = settle("the Game View", self.shows, |_| {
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
        let result = then(&mut session, &render, shown);
        session.exit_play_mode().expect("exit play");
        render.shutdown();
        result
    }
}

/// The ring files this editor process has in the directory it makes rings in.
fn ring_files() -> Vec<PathBuf> {
    let prefix = format!("play-frames-{}-", std::process::id());
    let Ok(entries) = ring_directory().and_then(std::fs::read_dir) else {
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
