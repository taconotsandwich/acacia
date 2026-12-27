//! Red-first regression suite for second-review findings 1 through 4: 20-key
//! curve windowing without dropping keys, preserving linear and stepped sibling
//! channels, per-channel Bezier handle edits, and preserving sibling curves and
//! TOML comments when inserting or deleting keyframes.

use acacia_animation2d::tracks::evaluate_bezier_2d;

use super::window_regression_tests::{WindowHarness, hero_skel_toml};
use crate::authoring::imported::{read_imported_clip_2d, read_imported_skeleton_2d};
use crate::authoring::{
    ChannelKeyEdit2D, ScalarSpanCurve2D, SkeletalClipPreview2D, inspect_clip_2d_channels, set_clip_2d_channel_keys,
};

#[test]
fn point1_dragging_one_key_on_20_key_curve_in_window_preserves_other_19_keys() {
    let mut clip = String::from(
        "\
type = \"acacia.animation2d.animationclip2d\"
schema = \"acacia.animation_clip_2d\"
version = 0
name = \"twenty\"
skeleton = \"project://assets/rigs/hero.acaciadata\"
duration = 2.0

[[timelines]]
kind = \"bone_rotate\"
bone = 1
",
    );
    for i in 0..20 {
        let t = i as f32 * 0.1;
        let v = i as f32 * 0.05;
        clip.push_str(&format!("\n[[timelines.keys]]\ntime = {t:.2}\nvalues = [{v:.3}]\n"));
    }
    let skel = hero_skel_toml("hero");
    let harness = WindowHarness::with_files(&[
        ("assets/rigs/hero.acaciadata", skel.into_bytes()),
        ("assets/clips/twenty.acaciadata", clip.into_bytes()),
    ]);
    harness.open_from_menu();

    let p1_x = harness.binding_number("anim2d-curve-point-1-x").unwrap_or(20.0) as f32 + 5.0;
    let p1_y = harness.binding_number("anim2d-curve-point-1-y").unwrap_or(70.0) as f32 + 5.0;
    harness.pointer_drag("anim2d-curve-point-1", [p1_x, p1_y], [p1_x, p1_y - 30.0]);

    let disk = std::fs::read_to_string(harness.project_path().join("assets/clips/twenty.acaciadata")).unwrap();
    let (_, channels) = inspect_clip_2d_channels(&disk).unwrap();
    assert_eq!(
        channels[0].keys.len(),
        20,
        "dragging 1 key on a 20-key curve must preserve all 20 keys"
    );
    assert!(channels[0].keys[1].value > 0.06, "dragged key 1 value must increase");
    for i in 0..20 {
        if i == 1 {
            continue;
        }
        let expected_t = i as f32 * 0.1;
        let expected_v = i as f32 * 0.05;
        assert!((channels[0].keys[i].time - expected_t).abs() < 1e-4, "key {i} time");
        assert!((channels[0].keys[i].value - expected_v).abs() < 1e-4, "key {i} value");
    }
    let key1_after_first_drag = channels[0].keys[1].value;

    // Page forward to keys [7..15] and drag point 1 (global key 8) while keeping the other 19 intact.
    harness.click("curve-page-next");
    let p8_x = harness.binding_number("anim2d-curve-point-1-x").unwrap_or(40.0) as f32 + 5.0;
    let p8_y = harness.binding_number("anim2d-curve-point-1-y").unwrap_or(70.0) as f32 + 5.0;
    harness.pointer_drag("anim2d-curve-point-1", [p8_x, p8_y], [p8_x, p8_y - 30.0]);

    let disk2 = std::fs::read_to_string(harness.project_path().join("assets/clips/twenty.acaciadata")).unwrap();
    let (_, channels2) = inspect_clip_2d_channels(&disk2).unwrap();
    assert_eq!(channels2[0].keys.len(), 20);
    assert!((channels2[0].keys[1].value - key1_after_first_drag).abs() < 1e-4);
    assert!(channels2[0].keys[8].value > 8.0 * 0.05 + 0.02);
    for i in 0..20 {
        if i == 1 || i == 8 {
            continue;
        }
        assert!((channels2[0].keys[i].value - i as f32 * 0.05).abs() < 1e-4, "key {i}");
    }
}

#[test]
fn point2_linear_and_stepped_sibling_channels_preserve_shape_when_editing_channel_curve() {
    let skel = hero_skel_toml("hero");
    let linear_clip = "\
type = \"acacia.animation2d.animationclip2d\"
schema = \"acacia.animation_clip_2d\"
version = 0
name = \"move_lin\"
skeleton = \"project://assets/rigs/hero.acaciadata\"
duration = 1.0

[[timelines]]
kind = \"bone_translate\"
bone = 1
[[timelines.keys]]
time = 0.0
values = [5.0, 0.0]
[[timelines.keys]]
time = 1.0
values = [10.0, 2.0]
";
    let stepped_clip = "\
type = \"acacia.animation2d.animationclip2d\"
schema = \"acacia.animation_clip_2d\"
version = 0
name = \"move_step\"
skeleton = \"project://assets/rigs/hero.acaciadata\"
duration = 1.0

[[timelines]]
kind = \"bone_translate\"
bone = 1
[[timelines.keys]]
time = 0.0
values = [5.0, 0.0]
curve = \"stepped\"
[[timelines.keys]]
time = 1.0
values = [10.0, 2.0]
";
    let harness = WindowHarness::with_files(&[
        ("assets/rigs/hero.acaciadata", skel.into_bytes()),
        ("assets/clips/move_lin.acaciadata", linear_clip.as_bytes().to_vec()),
        ("assets/clips/move_step.acaciadata", stepped_clip.as_bytes().to_vec()),
    ]);
    let skel_id = harness.asset_id("assets/rigs/hero.acaciadata");
    let lin_id = harness.asset_id("assets/clips/move_lin.acaciadata");
    let step_id = harness.asset_id("assets/clips/move_step.acaciadata");

    let res = set_clip_2d_channel_keys(
        &mut harness.session.borrow_mut(),
        &lin_id,
        0,
        1,
        &[
            ChannelKeyEdit2D {
                time: 0.0,
                value: 0.0,
                curve: ScalarSpanCurve2D::Bezier([0.25, 4.0, 0.75, 4.0]),
            },
            ChannelKeyEdit2D {
                time: 1.0,
                value: 2.0,
                curve: ScalarSpanCurve2D::Linear,
            },
        ],
    );
    assert!(res.is_success(), "{res:?}");

    let mid_x = {
        let sess = harness.session.borrow();
        let svc = sess.project_import_service().unwrap();
        let sk = read_imported_skeleton_2d(&svc, sess.editor_state(), skel_id.parse().unwrap()).unwrap();
        let (cl, _) = read_imported_clip_2d(&svc, sess.editor_state(), lin_id.parse().unwrap()).unwrap();
        let mut preview = SkeletalClipPreview2D::new(std::sync::Arc::new(sk), None, std::sync::Arc::new(cl));
        preview.scrub_to(0.5);
        preview.pose().local_poses()[1].trs.position.x - 10.0
    };
    assert!(
        (mid_x - 7.5).abs() < 1e-3,
        "linear sibling channel x (5->10) must sit at 7.5 at t=0.5, got {mid_x}"
    );

    let step_edit = set_clip_2d_channel_keys(
        &mut harness.session.borrow_mut(),
        &step_id,
        0,
        1,
        &[
            ChannelKeyEdit2D {
                time: 0.0,
                value: 0.0,
                curve: ScalarSpanCurve2D::Bezier([0.25, 4.0, 0.75, 4.0]),
            },
            ChannelKeyEdit2D {
                time: 1.0,
                value: 2.0,
                curve: ScalarSpanCurve2D::Linear,
            },
        ],
    );
    assert!(
        !step_edit.is_success(),
        "mixing Bezier on channel 1 with Stepped on channel 0 of coupled key must be refused, not silently linearized"
    );
}

#[test]
fn point3_apply_bezier_handles_in_window_changes_only_selected_channel() {
    let skel = hero_skel_toml("hero");
    let clip = "\
type = \"acacia.animation2d.animationclip2d\"
schema = \"acacia.animation_clip_2d\"
version = 0
name = \"move_xy\"
skeleton = \"project://assets/rigs/hero.acaciadata\"
duration = 1.0

[[timelines]]
kind = \"bone_translate\"
bone = 1
[[timelines.keys]]
time = 0.0
values = [5.0, 0.0]
[[timelines.keys]]
time = 1.0
values = [10.0, 2.0]
";
    let harness = WindowHarness::with_files(&[
        ("assets/rigs/hero.acaciadata", skel.into_bytes()),
        ("assets/clips/move_xy.acaciadata", clip.as_bytes().to_vec()),
    ]);
    let skel_id = harness.asset_id("assets/rigs/hero.acaciadata");
    let clip_id = harness.asset_id("assets/clips/move_xy.acaciadata");

    harness.open_from_menu();
    harness.click("curve-channel-next");
    harness.type_text("curve-cx1", "0.2");
    harness.type_text("curve-cy1", "3.0");
    harness.type_text("curve-cx2", "0.8");
    harness.type_text("curve-cy2", "-1.0");
    harness.click("curve-apply-handles");

    let (mid_x, mid_y) = {
        let sess = harness.session.borrow();
        let svc = sess.project_import_service().unwrap();
        let sk = read_imported_skeleton_2d(&svc, sess.editor_state(), skel_id.parse().unwrap()).unwrap();
        let (cl, _) = read_imported_clip_2d(&svc, sess.editor_state(), clip_id.parse().unwrap()).unwrap();
        let mut preview = SkeletalClipPreview2D::new(std::sync::Arc::new(sk), None, std::sync::Arc::new(cl));
        preview.scrub_to(0.5);
        let pos = preview.pose().local_poses()[1].trs.position;
        (pos.x - 10.0, pos.y)
    };
    let expected_y = evaluate_bezier_2d(0.0, 0.0, [0.2, 3.0, 0.8, -1.0], 1.0, 2.0, 0.5);
    assert!((mid_y - expected_y).abs() < 1e-2, "selected channel y must use Bezier");
    assert!(
        (mid_x - 7.5).abs() < 1e-3,
        "unselected channel x must stay linear at 7.5, got {mid_x}"
    );
}

#[test]
fn point4_inserting_and_deleting_key_preserves_other_channels_curves_and_comments() {
    let skel = hero_skel_toml("hero");
    let clip = "\
type = \"acacia.animation2d.animationclip2d\"
schema = \"acacia.animation_clip_2d\"
version = 0
name = \"insert_key\"
skeleton = \"project://assets/rigs/hero.acaciadata\"
duration = 1.0

[[timelines]]
kind = \"bone_translate\"
bone = 1
# Key0 preserved comment
[[timelines.keys]]
time = 0.0
values = [0.0, 0.0]
curve = [[0.2, 12.0, 0.8, 12.0], [0.33333334, 0.6666667, 0.6666667, 1.3333334]]
# Key1 preserved comment
[[timelines.keys]]
time = 1.0
values = [4.0, 2.0]
";
    let harness = WindowHarness::with_files(&[
        ("assets/rigs/hero.acaciadata", skel.into_bytes()),
        ("assets/clips/insert_key.acaciadata", clip.as_bytes().to_vec()),
    ]);
    let skel_id = harness.asset_id("assets/rigs/hero.acaciadata");
    let clip_id = harness.asset_id("assets/clips/insert_key.acaciadata");

    let expected_x = |t: f32| evaluate_bezier_2d(0.0, 0.0, [0.2, 12.0, 0.8, 12.0], 1.0, 4.0, t);

    let ins = set_clip_2d_channel_keys(
        &mut harness.session.borrow_mut(),
        &clip_id,
        0,
        1,
        &[
            ChannelKeyEdit2D {
                time: 0.0,
                value: 0.0,
                curve: ScalarSpanCurve2D::Linear,
            },
            ChannelKeyEdit2D {
                time: 0.5,
                value: 6.0,
                curve: ScalarSpanCurve2D::Linear,
            },
            ChannelKeyEdit2D {
                time: 1.0,
                value: 2.0,
                curve: ScalarSpanCurve2D::Linear,
            },
        ],
    );
    assert!(ins.is_success(), "{ins:?}");

    let disk = std::fs::read_to_string(harness.project_path().join("assets/clips/insert_key.acaciadata")).unwrap();
    assert!(
        disk.contains("# Key0 preserved comment"),
        "must keep key 0 comment: {disk}"
    );
    assert!(
        disk.contains("# Key1 preserved comment"),
        "must keep key 1 comment: {disk}"
    );

    {
        let sess = harness.session.borrow();
        let svc = sess.project_import_service().unwrap();
        let sk = read_imported_skeleton_2d(&svc, sess.editor_state(), skel_id.parse().unwrap()).unwrap();
        let (cl, _) = read_imported_clip_2d(&svc, sess.editor_state(), clip_id.parse().unwrap()).unwrap();
        let mut preview = SkeletalClipPreview2D::new(std::sync::Arc::new(sk), None, std::sync::Arc::new(cl));
        for t in [0.25_f32, 0.5, 0.75] {
            preview.scrub_to(t);
            let actual_x = preview.pose().local_poses()[1].trs.position.x - 10.0;
            assert!(
                (actual_x - expected_x(t)).abs() < 2e-2,
                "at t={t}, sibling Bezier channel x expected {}, got {actual_x}",
                expected_x(t)
            );
        }
    }

    // Delete the middle key (t=0.5) and verify remaining keys keep comments and Bezier sibling curve.
    let del = set_clip_2d_channel_keys(
        &mut harness.session.borrow_mut(),
        &clip_id,
        0,
        1,
        &[
            ChannelKeyEdit2D {
                time: 0.0,
                value: 0.0,
                curve: ScalarSpanCurve2D::Linear,
            },
            ChannelKeyEdit2D {
                time: 1.0,
                value: 2.0,
                curve: ScalarSpanCurve2D::Linear,
            },
        ],
    );
    assert!(del.is_success(), "{del:?}");
    let disk_after_del =
        std::fs::read_to_string(harness.project_path().join("assets/clips/insert_key.acaciadata")).unwrap();
    assert!(disk_after_del.contains("# Key0 preserved comment"));
    assert!(disk_after_del.contains("# Key1 preserved comment"));
    assert!(disk_after_del.contains("curve = ["));
}
