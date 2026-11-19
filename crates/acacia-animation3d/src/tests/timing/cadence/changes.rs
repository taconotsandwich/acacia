use super::*;
use crate::montage::{BlendCurve, BlendParams, Montage, MontageSection};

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
                let skeleton = app
                    .world
                    .get::<SkeletonRef>(entity)
                    .unwrap()
                    .skeleton
                    .clone();
                assert!(skeleton.reload_with(skeleton.get().unwrap().as_ref().clone()));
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
    app.world
        .resource_mut::<Time>()
        .advance_seconds_before_schedule(0.0);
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

fn montage(ids: SceneIds) -> Montage {
    let instant = BlendParams {
        duration: 0.0,
        curve: BlendCurve::Linear,
    };
    Montage {
        slot: "upper".into(),
        sections: vec![MontageSection {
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
    app.world
        .get::<Animator3D>(entity)
        .unwrap()
        .montage_instances()["upper"]
        .cursor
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
                let animator = app.world.get_component_mut::<Animator3D>(entity).unwrap();
                let mut graph = animator
                    .graph_instance
                    .graph
                    .get()
                    .unwrap()
                    .as_ref()
                    .clone();
                graph.parameter_layout.float_names.insert("rate".into(), 0);
                graph.parameter_layout.float_defaults.push(1.0);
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
                let server = app.world.resource_mut::<AssetServer>();
                crate::test_assets::load(server, montage_id, &montage);
            }
        }
        align(&mut app, entity, 4);
        tick(&mut app, 0.1, FrameExecution::UpdateOnly);
        close(cursor(&app, entity), 0.1);
        let animator = app.world.get_component_mut::<Animator3D>(entity).unwrap();
        match input {
            Input::Parameter => {
                let layout = animator.parameter_layout.clone();
                assert!(animator.set_float(&layout, "rate", 2.0));
            }
            Input::Speed => animator.speed = 2.0,
            Input::Montage => {
                animator.play_montage(
                    &montage,
                    montage_id,
                    crate::montage::MontagePlayOptions::new(
                        crate::montage::SlotReplacement::BlendOut,
                    ),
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
    assert_eq!(
        renders,
        [
            true, true, true, true, true, true, true, false, false, false
        ]
    );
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
        let [from, to, between] =
            [&poses[0], &poses[4], &draws[5]].map(|pose| pose[0].translation.x);
        assert!(from < between && between < to, "{from} {between} {to}");
        // Evaluated off the interval, or at the new level's shorter interval.
        let alpha = if level_change {
            app.world
                .get_component_mut::<Animator3D>(entity)
                .unwrap()
                .lod_level = 1;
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
