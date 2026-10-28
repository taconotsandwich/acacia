use std::time::Instant;

use acacia_ecs::{Active, Entity, LocalTransform3D};
use acacia_editor::session::EditorSession;
use acacia_editor_host::render_coordinator::RenderCoordinator;
use acacia_editor_play::frame_ring::FrameStorage;
use acacia_editor_protocol::EditorHostRequest;
use acacia_gpu::GpuDevice;
use acacia_gpu_test_support::gpu_or_skip;
use acacia_render3d::Camera3D;

use super::game_view::Parity;
use super::one_render_at_a_time;
use super::player_parity::{
    assert_same_frame, render_in_built_player, settle, start_player, HEIGHT, SETTLE_TIMEOUT, WIDTH,
};

#[path = "camera_effects_fixture.rs"]
mod fixture;

fn capture(session: &mut EditorSession, render: &RenderCoordinator) -> Vec<u8> {
    let (pixels, width, height) = render
        .capture_session_game_view(session, Some(WIDTH), Some(HEIGHT))
        .expect("capture camera effects");
    assert_eq!((width, height), (WIDTH, HEIGHT));
    pixels
}

fn fresh_capture(
    session: &mut EditorSession,
    render: &RenderCoordinator,
    last_sequence: &mut u64,
    before_edit: &[u8],
    deadline: Instant,
) -> Vec<u8> {
    loop {
        session.step_play_mode(0).expect("poll frame publication");
        let sequence = session
            .play_frames()
            .expect("the play ring")
            .newest_sequence();
        if sequence > *last_sequence {
            let pixels = capture(session, render);
            if session
                .play_frames()
                .expect("the play ring")
                .newest_sequence()
                == sequence
            {
                *last_sequence = sequence;
                if pixels != before_edit {
                    return pixels;
                }
            }
        }
        assert!(
            Instant::now() < deadline,
            "the edited camera published no fresh changed frame; last_ready={last_sequence}"
        );
    }
}

fn release_ready_baseline(session: &mut EditorSession, deadline: Instant) -> u64 {
    loop {
        session.step_play_mode(0).expect("poll the static baseline");
        let ring = session.play_frames().expect("the baseline ring");
        if let Some(frame) = ring.begin_read(0) {
            let sequence = frame.sequence();
            drop(frame);
            return sequence;
        }
        assert!(
            Instant::now() < deadline,
            "the static baseline produced no Ready frame to release"
        );
    }
}

fn edit_camera(session: &mut EditorSession, field: &str, value: &str) {
    let response = acacia_editor::host::EditorHost::new().dispatch(
        session,
        EditorHostRequest::new("Acacia.Editor.World.WorldInspector.SetComponentField")
            .with_argument("node", fixture::CAMERA.into())
            .with_argument("component", "Camera3D".into())
            .with_argument("field", field.into())
            .with_argument("value", value.into()),
    );
    assert!(response.is_success(), "camera live edit: {response:?}");
    assert!(
        !session
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.message.starts_with("Live edit skipped:")),
        "camera edit was skipped"
    );
}

fn settle_child(
    session: &mut EditorSession,
    render: &RenderCoordinator,
    before_edit: &[u8],
    phase: &str,
) -> Vec<u8> {
    let mut recent = [None; 2];
    let mut sequence = session
        .play_frames()
        .expect("the play ring")
        .newest_sequence();
    let pixels = settle(
        "camera effects in the play child",
        fixture::shows,
        |deadline| {
            let before_frame = session.play_status().frame;
            let before_ready = session
                .play_frames()
                .expect("the play ring")
                .newest_sequence();
            session.step_play_mode(1).expect("step edited camera");
            let after_frame = session.play_status().frame;
            let after_step_ready = session
                .play_frames()
                .expect("the play ring")
                .newest_sequence();
            let pixels = fresh_capture(session, render, &mut sequence, before_edit, deadline);
            let after_capture_ready = session
                .play_frames()
                .expect("the play ring")
                .newest_sequence();
            recent.rotate_left(1);
            recent[1] = Some((
                before_frame,
                before_ready,
                after_frame,
                after_step_ready,
                after_capture_ready,
            ));
            pixels
        },
    );
    eprintln!(
        "camera_effect_observation phase={phase} actual_storage={:?} \
         last_two=(before_frame,before_ready,after_frame,after_step_ready,after_capture_ready):{recent:?} \
         equals_pre_edit={}",
        session.play_frames().expect("the play ring").storage(),
        pixels == before_edit,
    );
    pixels
}

#[test]
fn game_view_depth_of_field_matches_the_player_and_live_camera_controls() {
    let _guard = one_render_at_a_time();
    let temp = tempfile::tempdir().expect("tempdir");
    let (project, assets) = fixture::stage(temp.path());
    let Some(sharp) = render_in_built_player(
        &fixture::world(false, false, 0.1, 0.0),
        &project,
        &assets,
        &temp.path().join("sharp"),
        (WIDTH, HEIGHT),
        fixture::shows,
    ) else {
        return;
    };
    let Some(focused) = render_in_built_player(
        &fixture::world(true, false, 2.0, 0.0),
        &project,
        &assets,
        &temp.path().join("focused"),
        (WIDTH, HEIGHT),
        fixture::shows,
    ) else {
        return;
    };
    let Some(gpu) = gpu_or_skip(GpuDevice::new_with_config(&super::graphics_config())) else {
        return;
    };
    let Some(parity) = Parity::stage(
        temp.path(),
        gpu,
        fixture::world(true, false, 0.1, 0.0),
        (project, assets),
        fixture::shows,
    ) else {
        return;
    };
    assert_ne!(parity.rendered, sharp, "defocus must change actual pixels");
    assert_ne!(
        parity.rendered, focused,
        "the focus plane must change actual pixels"
    );
    for storage in [FrameStorage::Gpu, FrameStorage::Memory] {
        parity.play_in_editor_through(storage, |session, render, shown| {
            assert_same_frame("defocused Game View", &shown, &parity.rendered);
            edit_camera(session, "EffectsDepthOfField", "false");
            assert_same_frame(
                "disabled depth of field",
                &settle_child(session, render, &shown, "disabled_dof"),
                &sharp,
            );
            edit_camera(session, "EffectsDepthOfField", "true");
            assert_same_frame(
                "re-enabled depth of field",
                &settle_child(session, render, &sharp, "re_enabled_dof"),
                &parity.rendered,
            );
            edit_camera(session, "LensFocusDistance", "2.0");
            assert_same_frame(
                "focused Game View",
                &settle_child(session, render, &parity.rendered, "focused_dof"),
                &focused,
            );
        });
    }
}

#[test]
fn game_view_motion_blur_matches_the_moving_player_and_paused_frames_are_sharp() {
    let _guard = one_render_at_a_time();
    let temp = tempfile::tempdir().expect("tempdir");
    let (project, assets) = fixture::stage(temp.path());
    let world = fixture::world(false, true, 2.0, 0.0);
    let Some(mut player) = start_player(
        &world,
        &project,
        &assets,
        &temp.path().join("moving"),
        (WIDTH, HEIGHT),
    ) else {
        return;
    };
    settle("the motion reference player", fixture::shows, |_| {
        player.next_frame()
    });
    let mut camera = None;
    player
        .app
        .world
        .query_each::<(Entity, &Camera3D), Active, ()>(|(entity, _)| camera = Some(entity));
    player
        .app
        .world
        .get_component_mut::<LocalTransform3D>(camera.expect("reference camera"))
        .expect("camera transform")
        .position
        .x = 0.2;
    let moving = player.next_frame();
    drop(player);
    let Some(sharp) = render_in_built_player(
        &fixture::world(false, false, 2.0, 0.2),
        &project,
        &assets,
        &temp.path().join("moved-sharp"),
        (WIDTH, HEIGHT),
        fixture::shows,
    ) else {
        return;
    };
    assert_ne!(
        moving, sharp,
        "the moving reference must actually blur pixels"
    );
    let Some(gpu) = gpu_or_skip(GpuDevice::new_with_config(&super::graphics_config())) else {
        return;
    };
    let Some(parity) = Parity::stage(temp.path(), gpu, world, (project, assets), fixture::shows)
    else {
        return;
    };
    for storage in [FrameStorage::Gpu, FrameStorage::Memory] {
        parity.play_in_editor_through(storage, |session, render, shown| {
            assert_same_frame("static motion-blur Game View", &shown, &parity.rendered);
            session
                .pause_play_mode()
                .expect("hold the child before moving");
            session
                .step_play_mode(1)
                .expect("publish a static baseline before the controlled move");
            let released = release_ready_baseline(session, Instant::now() + SETTLE_TIMEOUT);
            session.step_play_mode(0).expect("read the held frame");
            let held = session.play_status().frame;
            let sequence = session
                .play_frames()
                .expect("the held ring")
                .newest_sequence();
            let response = session.set_node_transform_3d(
                fixture::CAMERA,
                [0.2, 0.0, 2.0],
                [0.0, 1.0, 0.0, 0.0],
                [1.0; 3],
            );
            assert!(response.is_success(), "move the live camera: {response:?}");
            assert!(
                session
                    .apply_live_node_edit(
                        fixture::CAMERA,
                        &acacia_editor_play::LiveNodeEdit::Transform
                    )
                    .expect("forward the live camera transform"),
                "the real Play backend must receive the camera move"
            );
            session
                .step_play_mode(0)
                .expect("read the edited held frame");
            assert_eq!(
                session.play_status().frame,
                held,
                "applying an edit advanced the game"
            );
            // Earlier GPU copies may become Ready while the game stays held.
            // The released baseline slot remains Free until the next app frame.
            session.step_play_mode(1).expect("one moving frame");
            assert_eq!(
                session.play_status().frame,
                held + 1,
                "the controlled move needs exactly one simulation frame"
            );
            let after_step_ready = session.play_frames().expect("the stepped ring").newest_sequence();
            let mut fresh_sequence = sequence;
            let captured = fresh_capture(
                session,
                render,
                &mut fresh_sequence,
                &shown,
                Instant::now() + SETTLE_TIMEOUT,
            );
            eprintln!(
                "camera_effect_observation phase=moving requested_storage={storage:?} actual_storage={:?} \
                 released_ready={released} held_frame={held} held_ready={sequence} after_frame={} after_step_ready={after_step_ready} \
                 after_capture_ready={} equals_pre_edit={} equals_moved_static={}",
                session.play_frames().expect("the captured ring").storage(),
                session.play_status().frame,
                session.play_frames().expect("the captured ring").newest_sequence(),
                captured == shown,
                captured == sharp,
            );
            assert_same_frame("moving Game View", &captured, &moving);
            session.step_play_mode(0).expect("read paused frame");
            let paused = session.play_status().frame;
            render
                .capture_session_game_view(session, Some(WIDTH * 2), Some(HEIGHT))
                .expect("redraw paused at a new size");
            assert_same_frame(
                "paused motion-blur Game View",
                &capture(session, render),
                &sharp,
            );
            session
                .step_play_mode(0)
                .expect("read frame after paused redraw");
            assert_eq!(
                session.play_status().frame,
                paused,
                "paused captures advanced the game"
            );
        });
    }
}
