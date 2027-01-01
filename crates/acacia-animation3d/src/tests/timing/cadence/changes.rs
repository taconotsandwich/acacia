use super::*;
use crate::montage::{BlendParams, Montage3D, MontageSection3D};
use acacia_core::engine::ToScript;
use acacia_curve::Ease;

#[derive(Debug, Clone, Copy)]
enum Change {
    Nothing,
    GraphSwap,
    SkeletonReload,
    Restore,
}

#[test]
fn a_structural_change_evaluates_at_once_off_the_interval() {
    // Each change lands on the second of three skipped frames after the
    // evaluation at 0.1, having skipped 0.05 s.
    for (change, expected) in [
        (Change::Nothing, 0.1),
        // The new graph starts over with the skipped time.
        (Change::GraphSwap, 0.12),
        (Change::SkeletonReload, 0.22),
        // The restored cursor drops the time skipped before the restore.
        (Change::Restore, 0.17),
    ] {
        let (mut app, entity) = cadenced(SceneIds::new(), 2);
        align(&mut app, entity, 4);
        tick(&mut app, 0.1, FrameExecution::UpdateOnly);
        let mut saved = AnimationSnapshot::capture(&app.world, entity).unwrap();
        tick(&mut app, 0.05, FrameExecution::UpdateOnly);
        close(cursor(&app, entity), 0.1);
        match change {
            Change::Nothing => {}
            Change::GraphSwap => {
                let graph = app
                    .world
                    .get::<Animator3D>(entity)
                    .unwrap()
                    .graph_instance
                    .graph
                    .get()
                    .unwrap()
                    .as_ref()
                    .clone();
                app.world
                    .get_component_mut::<Animator3D>(entity)
                    .unwrap()
                    .set_graph_handle(loaded(graph));
            }
            Change::SkeletonReload => {
                let skeleton = app.world.get::<SkeletonRef>(entity).unwrap().skeleton.clone();
                assert!(acacia_loader::engine::handle_reload_with(
                    &skeleton,
                    skeleton.get().unwrap().as_ref().clone()
                ));
            }
            Change::Restore => saved.restore(&mut app.world).unwrap(),
        }
        tick(&mut app, 0.07, FrameExecution::UpdateOnly);
        close(cursor(&app, entity), expected);
    }
}

#[test]
fn a_new_animator_evaluates_at_once_then_keeps_its_phase() {
    let (mut app, entity) = cadenced(SceneIds::new(), 2);
    align(&mut app, entity, 4);
    // One frame past the phase.
    acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>()).advance_seconds_before_schedule(0.0);
    let expected = [0.1, 0.1, 0.1, 0.28];
    for (dt, expected) in [0.1, 0.05, 0.07, 0.06].into_iter().zip(expected) {
        tick(&mut app, dt, FrameExecution::UpdateOnly);
        close(cursor(&app, entity), expected);
    }
}

#[derive(Debug, Clone, Copy)]
enum Input {
    Parameter,
    Speed,
    Montage,
}

fn montage(ids: SceneIds) -> Montage3D {
    let instant = BlendParams {
        duration: 0.0,
        curve: Ease::Linear,
    };
    Montage3D {
        slot: "upper".into(),
        sections: vec![MontageSection3D {
            name: "only".into(),
            clip: ids.clip.into(),
            clip_start: 0.2,
            clip_end: 0.9,
            next_section: None,
            speed: 1.0,
            tags: Vec::new(),
        }],
        duration: 0.7,
        blend_in: instant,
        blend_out: instant,
        blend_out_trigger: 0.0,
        root_motion: false,
        interruption: Default::default(),
    }
}

fn montage_cursor(app: &App, entity: Entity) -> f32 {
    app.world.get::<Animator3D>(entity).unwrap().montage_instances()["upper"].cursor
}

#[test]
fn a_skipped_input_waits_for_the_next_evaluation_and_covers_its_window() {
    for input in [Input::Parameter, Input::Speed, Input::Montage] {
        let ids = SceneIds::new();
        let (mut app, entity) = cadenced(ids, 2);
        let montage_id = AssetId::new();
        let montage = montage(ids);
        match input {
            Input::Parameter => {
                let mut animator = app.world.get_component_mut::<Animator3D>(entity).unwrap();
                let mut graph = animator.graph_instance.graph.get().unwrap().as_ref().clone();
                acacia_animation_core::engine::parameter_layout_float_names_mut(&mut graph.parameter_layout)
                    .insert("rate".into(), 0);
                acacia_animation_core::engine::parameter_layout_float_defaults_mut(&mut graph.parameter_layout)
                    .push(1.0);
                graph.nodes[0] = GraphNode::SampleClip {
                    clip: ids.clip.into(),
                    cursor_offset: 0,
                    speed_param: Some(0),
                    out: 0,
                };
                animator.set_graph_handle(loaded(graph));
            }
            Input::Speed => {}
            Input::Montage => {
                let mut server = app.world.resource_mut::<AssetServer>();
                crate::test_assets::load(&mut server, montage_id, &montage);
            }
        }
        align(&mut app, entity, 4);
        tick(&mut app, 0.1, FrameExecution::UpdateOnly);
        close(cursor(&app, entity), 0.1);
        let mut animator = app.world.get_component_mut::<Animator3D>(entity).unwrap();
        match input {
            Input::Parameter => {
                assert!(animator.set_float(&acacia_animation_core::engine::animation_float_named("rate"), 2.0));
            }
            Input::Speed => animator.speed = 2.0,
            Input::Montage => {
                animator.play_loaded_montage(
                    &montage,
                    montage_id,
                    crate::montage::MontagePlayOptions::new(acacia_animation_core::SlotReplacement::BlendOut),
                );
            }
        }
        for dt in [0.05, 0.07, 0.06] {
            tick(&mut app, dt, FrameExecution::UpdateOnly);
            close(cursor(&app, entity), 0.1);
            if matches!(input, Input::Montage) {
                close(montage_cursor(&app, entity), 0.2);
            }
        }
        // The next evaluation applies the input to the whole 0.27 s window.
        tick(&mut app, 0.09, FrameExecution::UpdateOnly);
        match input {
            Input::Parameter | Input::Speed => close(cursor(&app, entity), 0.64),
            Input::Montage => {
                close(cursor(&app, entity), 0.37);
                close(montage_cursor(&app, entity), 0.47);
            }
        }
    }
}

#[test]
fn on_demand_frames_continue_until_the_drawn_pose_arrives() {
    let ids = SceneIds::new();
    let (mut app, entity) = cadenced(ids, 2);
    {
        let demand = app.world.resource::<FrameDemand>();
        demand.set_update_mode(acacia_app::FrameUpdateMode::OnDemand);
        demand.set_render_mode(acacia_app::FrameRenderMode::OnDemand);
    }
    align(&mut app, entity, 4);
    let (mut renders, mut drawn_x) = (Vec::new(), Vec::new());
    let dts = [0.1, 0.05, 0.07, 0.06, 0.09, 0.1, 0.1, 0.1, 0.1, 0.1];
    for (frame, dt) in dts.into_iter().enumerate() {
        if frame == 2 {
            // Settles on its second evaluation, two frames later.
            app.world
                .get_component_mut::<Animator3D>(entity)
                .unwrap()
                .set_graph_handle(rest_graph(ids));
        }
        app.world.resource::<FrameDemand>().take_work();
        tick(&mut app, dt, FrameExecution::UpdateAndRender);
        renders.push(app.world.resource::<FrameDemand>().take_work().render);
        drawn_x.push(drawn(&app, entity)[0].translation.x);
    }
    assert_eq!(renders, [true, true, true, true, true, true, true, false, false, false]);
    for (frame, expected) in (2..=6).zip([0.075, 0.05, 0.0375, 0.025, 0.0125]) {
        close(drawn_x[frame], expected);
    }
    assert_eq!(drawn(&app, entity), [BoneTransform::IDENTITY]);
    assert_eq!(pose(&app, entity), [BoneTransform::IDENTITY]);
}

#[test]
fn the_drawn_pose_continues_from_where_it_was_when_an_evaluation_lands() {
    for level_change in [false, true] {
        let ids = SceneIds::new();
        let (mut app, entity) = cadenced(ids, 2);
        align(&mut app, entity, 4);
        let (mut poses, mut draws) = (Vec::new(), Vec::new());
        for _ in 0..6 {
            tick(&mut app, 0.1, FrameExecution::UpdateAndRender);
            poses.push(pose(&app, entity));
            draws.push(drawn(&app, entity));
        }
        // Between the evaluations at 0.1 and 0.5, the second frame after the
        // later one draws halfway.
        let [from, to, between] = [&poses[0], &poses[4], &draws[5]].map(|pose| pose[0].translation.x);
        assert!(from < between && between < to, "{from} {between} {to}");
        // Evaluated off the interval, or at the new level's shorter interval.
        let alpha = if level_change {
            app.world.get_component_mut::<Animator3D>(entity).unwrap().lod_level = 1;
            0.5
        } else {
            app.world
                .get_component_mut::<Animator3D>(entity)
                .unwrap()
                .set_graph_handle(rest_graph(ids));
            0.25
        };
        tick(&mut app, 0.1, FrameExecution::UpdateAndRender);
        let now = pose(&app, entity);
        let expected: Vec<_> = draws[5]
            .iter()
            .zip(&now)
            .map(|(from, now)| blend_bone(from, now, alpha))
            .collect();
        assert_eq!(drawn(&app, entity), expected, "level change {level_change}");
    }
}

#[test]
fn hold_drawn_at_full_alpha_replaces_history_without_blending_from_stale_pose() {
    let ids = SceneIds::new();
    let (mut app, entity) = cadenced(ids, 2);
    let clip = app
        .world
        .resource::<AssetServer>()
        .get_handle::<AnimationClip3D>(ids.clip)
        .unwrap();
    let mut jumped = clip.get().unwrap().as_ref().clone();
    jumped.tracks.resident_mut().unwrap().bones[0].translations = Curve::new(
        vec![
            CurveKey::new(0.0, (Vec3::X * 10_000_000.0).to_script()),
            CurveKey::new(0.05, (Vec3::X * 10_000_000.0).to_script()),
            CurveKey::new(0.25, (Vec3::X * 0.1).to_script()),
            CurveKey::new(0.45, (Vec3::X * 0.3).to_script()),
            CurveKey::new(1.0, (Vec3::X * 0.3).to_script()),
        ],
        CurveInterpolation::Linear,
    )
    .unwrap();
    // Blending from an antipodal prior rotation flips `slerp` sign even at alpha 1.
    jumped.tracks.resident_mut().unwrap().bones[0].rotations = Curve::new(
        vec![
            CurveKey::new(0.0, Quat::from_rotation_y(1.8).to_script()),
            CurveKey::new(0.06, Quat::from_rotation_y(1.8).to_script()),
            CurveKey::new(0.24, Quat::from_rotation_y(-1.8).to_script()),
            CurveKey::new(0.26, Quat::from_rotation_y(-1.8).to_script()),
            CurveKey::new(0.44, Quat::from_rotation_y(-1.2).to_script()),
            CurveKey::new(1.0, Quat::from_rotation_y(-1.2).to_script()),
        ],
        CurveInterpolation::Linear,
    )
    .unwrap();
    assert!(acacia_loader::engine::handle_reload_with(&clip, jumped));
    align(&mut app, entity, 4);

    for frame in 0..9 {
        let execution = if frame % 4 == 0 {
            FrameExecution::UpdateAndRender
        } else {
            FrameExecution::UpdateOnly
        };
        tick(&mut app, 0.05, execution);
    }
    tick(&mut app, 0.05, FrameExecution::UpdateAndRender);
    let pose = drawn(&app, entity);
    let expected = Quat::from_rotation_y(-1.5);
    close(pose[0].translation.x, 0.2);
    close(pose[0].rotation.w, expected.w);
    close(pose[0].rotation.y, expected.y);
}

#[test]
fn hold_drawn_during_partial_alpha_drops_stale_history_after_external_pose_edit() {
    let ids = SceneIds::new();
    let (mut app, entity) = cadenced(ids, 2);
    set_intervals(&mut app, &[1, 3, 6]);
    align(&mut app, entity, 6);

    for frame in 0..9 {
        let execution = if frame == 0 || frame == 6 {
            FrameExecution::UpdateAndRender
        } else {
            FrameExecution::UpdateOnly
        };
        tick(&mut app, 0.05, execution);
    }

    app.world
        .get_component_mut::<PoseOutput>(entity)
        .unwrap()
        .local_transforms[0]
        .translation
        .x = 5.0;
    app.world.get_component_mut::<Animator3D>(entity).unwrap().lod_level = 1;

    tick(&mut app, 0.05, FrameExecution::UpdateAndRender);
    tick(&mut app, 0.05, FrameExecution::UpdateAndRender);
    close(drawn(&app, entity)[0].translation.x, 2.0);
}
