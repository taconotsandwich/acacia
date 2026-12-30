//! End-to-end headless editor tests for Universal and Rect built-in tools
//! driven through `host::start` (the entry point of `acacia internal
//! editor-host`) on editor state and undo history, without GPU rendering.

use std::fs;
use std::rc::Rc;

use acacia_editor::host::EditorHost;
use acacia_editor::session::EditorRefreshHint;
use acacia_editor::state::NodeDimension;
use acacia_editor_host::editor_services::EditorServices;
use acacia_editor_host::viewport_input::{WorldPointer, WorldPointerPhase};
use acacia_editor_protocol::EditorHostRequest;
use acacia_editor_protocol::viewport::{SnapSettings, ToolModifiers};

use super::start;

fn rendering_project() -> tempfile::TempDir {
    let temp = tempfile::tempdir().unwrap();
    fs::write(
        temp.path().join("headless-tools.acaprj"),
        concat!(
            "[project]\nversion = \"0.1.0\"\n",
            "[engine]\nversion = \"0.1.0\"\n[engine.packages]\n",
            "enabled = [\"acacia-rendering\", \"acacia-rendering2d\", \"acacia-rendering3d\"]\n",
        ),
    )
    .unwrap();
    temp
}

fn project_world(vp: [f32; 16], size: [f32; 2], pt: [f32; 3]) -> [f32; 2] {
    let cx = vp[0] * pt[0] + vp[4] * pt[1] + vp[8] * pt[2] + vp[12];
    let cy = vp[1] * pt[0] + vp[5] * pt[1] + vp[9] * pt[2] + vp[13];
    let cw = vp[3] * pt[0] + vp[7] * pt[1] + vp[11] * pt[2] + vp[15];
    assert!(cw > 1e-5, "point behind camera: {pt:?}");
    let ndc_x = cx / cw;
    let ndc_y = cy / cw;
    [(ndc_x + 1.0) * 0.5 * size[0], (1.0 - ndc_y) * 0.5 * size[1]]
}

fn dp_scale_at(services: &Rc<EditorServices>, origin: [f32; 3], logical_px: f32) -> f32 {
    let cam = services.render().viewport_tool_camera_view();
    let vp_h = cam.viewport_size.y.max(1.0);
    let px = logical_px * cam.scale_factor;
    if cam.orthographic {
        return cam.ortho_world_height * (px / vp_h);
    }
    let dx = origin[0] - cam.position.x;
    let dy = origin[1] - cam.position.y;
    let dz = origin[2] - cam.position.z;
    let depth = (dx * cam.forward.x + dy * cam.forward.y + dz * cam.forward.z).max(0.05);
    2.0 * depth * (cam.fov_y_rad * 0.5).tan() * (px / vp_h)
}

fn view_dir_at(services: &Rc<EditorServices>, origin: [f32; 3]) -> [f32; 3] {
    let cam = services.render().viewport_tool_camera_view();
    let dx = cam.position.x - origin[0];
    let dy = cam.position.y - origin[1];
    let dz = cam.position.z - origin[2];
    let len = (dx * dx + dy * dy + dz * dz).sqrt().max(1e-6);
    [dx / len, dy / len, dz / len]
}

fn drag_world(services: &Rc<EditorServices>, from: [f32; 3], to: [f32; 3]) {
    let view = services.render().viewport_tool_view();
    let p0 = project_world(view.view_projection, view.size, from);
    let p1 = project_world(view.view_projection, view.size, to);
    let mid = [(p0[0] + p1[0]) * 0.5, (p0[1] + p1[1]) * 0.5];
    for (phase, pos) in [
        (WorldPointerPhase::Down, p0),
        (WorldPointerPhase::Move, mid),
        (WorldPointerPhase::Move, p1),
        (WorldPointerPhase::Up, p1),
    ] {
        services.world_pointer(WorldPointer {
            phase,
            button: "left",
            modifiers: ToolModifiers::default(),
            position: pos,
            buffer_position: pos,
        });
    }
    let mut session = services.session().borrow_mut();
    services
        .render()
        .refresh_editor(&mut session, &[EditorRefreshHint::World]);
}

fn clear_undo(services: &Rc<EditorServices>) {
    let res = EditorHost::new().dispatch(
        &mut services.session().borrow_mut(),
        EditorHostRequest::new("Acacia.Editor.Session.Undo.Clear"),
    );
    assert!(res.is_success(), "{res:?}");
}

fn sync_world(services: &Rc<EditorServices>) {
    let mut session = services.session().borrow_mut();
    services
        .render()
        .refresh_editor(&mut session, &[EditorRefreshHint::World]);
}

fn activate_tool(services: &Rc<EditorServices>, id: &str) {
    let res = services.activate_tool(id);
    assert!(res.is_success(), "activate {id}: {}", res.message);
    {
        let mut session = services.session().borrow_mut();
        services.render().refresh_editor(&mut session, &res.refresh_hints);
    }
    clear_undo(services);
}

fn node_pose_3d(services: &Rc<EditorServices>, id: &str) -> ([f32; 3], [f32; 4], [f32; 3]) {
    let snapshot = services.session().borrow().snapshot();
    let node = snapshot.nodes.iter().find(|n| n.id == id).expect("node exists");
    node.transform_3d_shape().expect("transform")
}

fn node_pose_2d(services: &Rc<EditorServices>, id: &str) -> ([f32; 2], f32, [f32; 2]) {
    let snapshot = services.session().borrow().snapshot();
    let node = snapshot.nodes.iter().find(|n| n.id == id).expect("node exists");
    let tr = node.transform_2d.as_ref().expect("2D transform");
    (tr.position, tr.rotation, tr.scale)
}

fn assert_single_undo_restores_3d(services: &Rc<EditorServices>, id: &str, expected: ([f32; 3], [f32; 4], [f32; 3])) {
    assert!(
        services.session().borrow().editor_state().next_undo_label().is_some(),
        "expected an undo step"
    );
    assert!(services.session().borrow_mut().undo().is_success());
    sync_world(services);
    let after = node_pose_3d(services, id);
    for i in 0..3 {
        assert!(
            (after.0[i] - expected.0[i]).abs() < 1e-4,
            "pos: {after:?} vs {expected:?}"
        );
        assert!(
            (after.2[i] - expected.2[i]).abs() < 1e-4,
            "scale: {after:?} vs {expected:?}"
        );
    }
    let dot = (after.1[0] * expected.1[0]
        + after.1[1] * expected.1[1]
        + after.1[2] * expected.1[2]
        + after.1[3] * expected.1[3])
        .abs();
    assert!((dot - 1.0).abs() < 1e-4, "rot: {after:?} vs {expected:?}");
    assert_eq!(
        services.session().borrow().editor_state().next_undo_label(),
        None,
        "expected exactly one undo step"
    );
}

fn assert_single_undo_restores_2d(services: &Rc<EditorServices>, id: &str, expected: ([f32; 2], f32, [f32; 2])) {
    assert!(
        services.session().borrow().editor_state().next_undo_label().is_some(),
        "expected an undo step"
    );
    assert!(services.session().borrow_mut().undo().is_success());
    sync_world(services);
    let after = node_pose_2d(services, id);
    for i in 0..2 {
        assert!(
            (after.0[i] - expected.0[i]).abs() < 1e-4,
            "pos2d: {after:?} vs {expected:?}"
        );
        assert!(
            (after.2[i] - expected.2[i]).abs() < 1e-4,
            "scale2d: {after:?} vs {expected:?}"
        );
    }
    assert!((after.1 - expected.1).abs() < 1e-4, "rot2d: {after:?} vs {expected:?}");
    assert_eq!(
        services.session().borrow().editor_state().next_undo_label(),
        None,
        "expected exactly one undo step"
    );
}

fn quat_z(rad: f32) -> [f32; 4] {
    let half = rad * 0.5;
    [0.0, 0.0, half.sin(), half.cos()]
}

fn rotate_z(v: [f32; 2], rad: f32) -> [f32; 2] {
    let (s, c) = rad.sin_cos();
    [c * v[0] - s * v[1], s * v[0] + c * v[1]]
}

#[test]
fn headless_host_universal_and_rect_tools_edit_state_with_single_undo_steps() {
    let temp = rendering_project();
    let thread = start(Some(temp.path()), false).expect("headless editor host starts");
    let handle = thread.handle();

    handle
        .with_services(|services| {
            assert!(services.session().borrow_mut().new_world(None).is_success());
            services.render().with_viewport(|view| view.resize(800, 600));
            let node3d = {
                let mut session = services.session().borrow_mut();
                let (res, id) = session.create_node_with_preset("Target3D", &[], NodeDimension::D3);
                assert!(res.is_success(), "{}", res.message);
                let id = id.unwrap();
                assert!(session.select_node(&id).is_success());
                id
            };
            sync_world(services);
            services.render().frame_viewport_origin();
            clear_undo(services);

            // 1. Universal 3D: arrow moves, ring rotates, scale handle scales (one undo step each).
            activate_tool(services, "universal");
            let origin = [0.0, 0.0, 0.0];
            let g_scale = dp_scale_at(services, origin, 96.0);
            let start3d = node_pose_3d(services, &node3d);

            let arrow_tip = [g_scale * 1.15, 0.0, 0.0];
            drag_world(services, arrow_tip, [arrow_tip[0] + 0.8, 0.0, 0.0]);
            let moved = node_pose_3d(services, &node3d);
            assert!(
                (moved.0[0] - 0.8).abs() < 0.08 && moved.0[1].abs() < 1e-3 && moved.2 == [1.0, 1.0, 1.0],
                "universal 3D arrow move: {moved:?}"
            );
            assert_single_undo_restores_3d(services, &node3d, start3d);

            let vdir = view_dir_at(services, origin);
            let sx = if vdir[0] >= 0.0 { 1.0 } else { -1.0 };
            let sy = if vdir[1] >= 0.0 { 1.0 } else { -1.0 };
            let ring_r = g_scale * 0.78;
            let ring_start = [sx * 0.707_106_77 * ring_r, sy * 0.707_106_77 * ring_r, 0.0];
            let ring_end = [sx * 0.258_819_04 * ring_r, sy * 0.965_925_8 * ring_r, 0.0];
            drag_world(services, ring_start, ring_end);
            let rotated = node_pose_3d(services, &node3d);
            assert!(
                rotated.1[2].abs() > 0.15 && rotated.0[0].abs() < 1e-4 && rotated.2 == [1.0, 1.0, 1.0],
                "universal 3D ring rotate: {rotated:?}"
            );
            assert_single_undo_restores_3d(services, &node3d, start3d);

            let scale_box = [g_scale * 1.15 * 0.82, 0.0, 0.0];
            drag_world(services, scale_box, [scale_box[0] + 0.5, 0.0, 0.0]);
            let scaled = node_pose_3d(services, &node3d);
            assert!(
                scaled.2[0] > 1.2 && scaled.0[0].abs() < 1e-4,
                "universal 3D scale handle: {scaled:?}"
            );
            assert_single_undo_restores_3d(services, &node3d, start3d);

            // 2. Rect 3D on plain node without bounds: center moves, edge resizes with opposite edge fixed.
            activate_tool(services, "rect");
            let half = (g_scale * 0.85).max(0.25);
            drag_world(services, [0.0, 0.0, 0.0], [0.4, 0.2, 0.0]);
            let rect_moved = node_pose_3d(services, &node3d);
            assert!(
                (rect_moved.0[0] - 0.4).abs() < 0.08
                    && (rect_moved.0[1] - 0.2).abs() < 0.08
                    && rect_moved.2 == [1.0, 1.0, 1.0],
                "rect 3D center move: {rect_moved:?}"
            );
            assert_single_undo_restores_3d(services, &node3d, start3d);

            drag_world(services, [half, 0.0, 0.0], [half * 2.0, 0.0, 0.0]);
            let rect_resized = node_pose_3d(services, &node3d);
            assert!(
                (rect_resized.2[0] - 1.5).abs() < 0.08 && (rect_resized.0[0] - half * 0.5).abs() < 0.08,
                "rect 3D edge resize (no bounds): {rect_resized:?}"
            );
            assert_single_undo_restores_3d(services, &node3d, start3d);

            // 3. Multi-selection with Rect: active node resizes, secondary node stays untouched.
            let secondary = {
                let mut session = services.session().borrow_mut();
                session.clear_selection();
                let (res, id) = session.create_node_with_preset("Secondary3D", &[], NodeDimension::D3);
                assert!(res.is_success());
                let id = id.unwrap();
                assert!(
                    session
                        .set_node_transform(&id, [2.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], [1.0, 1.0, 1.0])
                        .is_success()
                );
                assert!(session.select_nodes(&[node3d.clone(), id.clone()]).is_success());
                id
            };
            sync_world(services);
            clear_undo(services);
            let sec_before = node_pose_3d(services, &secondary);
            drag_world(services, [half, 0.0, 0.0], [half * 1.8, 0.0, 0.0]);
            assert!(node_pose_3d(services, &node3d).2[0] > 1.3);
            assert_eq!(node_pose_3d(services, &secondary), sec_before);
            assert_single_undo_restores_3d(services, &node3d, start3d);

            // 4. Parented + rotated + mirrored node: opposite corner stays fixed and dragging past clamps.
            let child = {
                let mut session = services.session().borrow_mut();
                session.clear_selection();
                let (res, parent_id) = session.create_node_with_preset("Parent3D", &[], NodeDimension::D3);
                assert!(res.is_success());
                let parent_id = parent_id.unwrap();
                let parent_rot = 25.0_f32.to_radians();
                assert!(
                    session
                        .set_node_transform(&parent_id, [0.3, -0.2, 0.0], quat_z(parent_rot), [2.0, 2.0, 1.0])
                        .is_success()
                );
                assert!(session.select_node(&parent_id).is_success());
                let (res, child_id) = session.create_node_with_preset("Child3D", &[], NodeDimension::D3);
                assert!(res.is_success());
                let child_id = child_id.unwrap();
                let parent_check = session
                    .snapshot()
                    .nodes
                    .iter()
                    .find(|n| n.id == child_id)
                    .unwrap()
                    .parent_id
                    .clone();
                if parent_check.as_deref() != Some(parent_id.as_str()) {
                    assert!(session.reparent_node(&child_id, Some(&parent_id)).is_success());
                }
                assert!(
                    session
                        .set_node_transform(
                            &child_id,
                            [0.1, 0.05, 0.0],
                            quat_z(15.0_f32.to_radians()),
                            [-1.0, 1.0, 1.0],
                        )
                        .is_success()
                );
                assert!(session.select_node(&child_id).is_success());
                child_id
            };
            sync_world(services);
            clear_undo(services);
            let child_start = node_pose_3d(services, &child);
            let parent_rot = 25.0_f32.to_radians();
            let total_rot = 40.0_f32.to_radians();
            let child_in_parent = rotate_z([0.1 * 2.0, 0.05 * 2.0], parent_rot);
            let child_origin = [0.3 + child_in_parent[0], -0.2 + child_in_parent[1], 0.0];
            let child_half = (dp_scale_at(services, child_origin, 96.0) * 0.85).max(0.25);
            let u = [total_rot.cos(), total_rot.sin(), 0.0];
            let right_edge = [
                child_origin[0] + u[0] * child_half,
                child_origin[1] + u[1] * child_half,
                0.0,
            ];
            let opp_before = [
                child_origin[0] - u[0] * child_half,
                child_origin[1] - u[1] * child_half,
                0.0,
            ];
            let pull_out = [right_edge[0] + u[0] * 0.5, right_edge[1] + u[1] * 0.5, 0.0];
            drag_world(services, right_edge, pull_out);
            let child_after = node_pose_3d(services, &child);
            assert!(child_after.2[0] < -1.1, "mirror sign preserved: {child_after:?}");
            let new_child_in_parent = rotate_z([child_after.0[0] * 2.0, child_after.0[1] * 2.0], parent_rot);
            let new_origin = [0.3 + new_child_in_parent[0], -0.2 + new_child_in_parent[1], 0.0];
            let new_half = child_half * child_after.2[0].abs();
            let opp_after = [new_origin[0] - u[0] * new_half, new_origin[1] - u[1] * new_half, 0.0];
            assert!(
                (opp_after[0] - opp_before[0]).abs() < 0.05 && (opp_after[1] - opp_before[1]).abs() < 0.05,
                "opposite edge drifted: before={opp_before:?} after={opp_after:?}"
            );
            assert_single_undo_restores_3d(services, &child, child_start);

            // Dragging past opposite edge clamps magnitude to 0.01 without flipping mirror sign.
            let past_opp = [opp_before[0] - u[0] * 1.0, opp_before[1] - u[1] * 1.0, 0.0];
            drag_world(services, right_edge, past_opp);
            let clamped = node_pose_3d(services, &child);
            assert!(
                (clamped.2[0] - (-0.01)).abs() < 1e-3,
                "expected clamp to -0.01 without flip: {clamped:?}"
            );
            assert_single_undo_restores_3d(services, &child, child_start);

            // 5. 2D view: Universal move + rotate and Rect resize with grid snap and 2D pixel snap.
            services.set_viewport_view_mode(1).expect("switch to 2D view");
            services.render().pan_viewport(0.0, 0.0);
            services.render().frame_viewport_origin();
            let node2d = {
                let mut session = services.session().borrow_mut();
                session.clear_selection();
                let (res, id) = session.create_node_with_preset("Target2D", &[], NodeDimension::D2);
                assert!(res.is_success());
                let id = id.unwrap();
                assert!(session.select_node(&id).is_success());
                id
            };
            sync_world(services);
            clear_undo(services);
            let start2d = node_pose_2d(services, &node2d);

            activate_tool(services, "universal");
            let scale2d = dp_scale_at(services, [0.0, 0.0, 0.0], 84.0);
            drag_world(services, [scale2d * 0.6, 0.0, 0.0], [scale2d * 0.6 + 0.5, 0.0, 0.0]);
            let moved2d = node_pose_2d(services, &node2d);
            assert!(
                (moved2d.0[0] - 0.5).abs() < 0.05 && moved2d.0[1].abs() < 1e-3,
                "{moved2d:?}"
            );
            assert_single_undo_restores_2d(services, &node2d, start2d);

            let ring2d = scale2d * 0.72;
            drag_world(
                services,
                [0.707_106_77 * ring2d, 0.707_106_77 * ring2d, 0.0],
                [0.0, ring2d, 0.0],
            );
            let rot2d = node_pose_2d(services, &node2d);
            assert!(
                (rot2d.1 - core::f32::consts::FRAC_PI_4).abs() < 0.08,
                "universal 2D ring rotate: {rot2d:?}"
            );
            assert_single_undo_restores_2d(services, &node2d, start2d);

            activate_tool(services, "rect");
            let half2d = scale2d * 0.7;
            services.render().set_viewport_snap_settings(SnapSettings {
                enabled: true,
                move_step: 0.5,
                rotate_degrees: 15.0,
                scale_step: 0.25,
            });
            drag_world(services, [half2d, 0.0, 0.0], [half2d + 0.37, 0.0, 0.0]);
            let snapped_rect = node_pose_2d(services, &node2d);
            let expected_width = 2.0 * half2d + 0.5;
            let expected_scale_x = expected_width / (2.0 * half2d);
            assert!(
                (snapped_rect.2[0] - expected_scale_x).abs() < 0.05,
                "rect 2D grid snap: got={snapped_rect:?} expected_sx={expected_scale_x}"
            );
            assert_single_undo_restores_2d(services, &node2d, start2d);

            services.render().set_viewport_snap_settings(SnapSettings::default());
            {
                let mut session = services.session().borrow_mut();
                session.set_pixel_snap_2d(true);
                let snap = session.snapshot();
                services.render().with_viewport(|view| view.sync_snapshot(&snap));
            }
            drag_world(services, [half2d, 0.0, 0.0], [half2d + 0.1234, 0.0, 0.0]);
            let pixel_rect = node_pose_2d(services, &node2d);
            let new_right_edge = pixel_rect.0[0] + half2d * pixel_rect.2[0];
            assert!(
                ((new_right_edge * 100.0) - (new_right_edge * 100.0).round()).abs() < 1e-2,
                "rect 2D pixel snap edge not on 1/PPU grid: right={new_right_edge} pose={pixel_rect:?}"
            );
            assert_single_undo_restores_2d(services, &node2d, start2d);
        })
        .expect("services ran");

    thread.stop().expect("headless editor host stops cleanly");
}
