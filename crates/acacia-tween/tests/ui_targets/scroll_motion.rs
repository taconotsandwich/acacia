use std::time::Duration;

use acacia_app::{FrameDemand, FrameRenderMode, FrameUpdateMode, Time};
use acacia_core::Entity;
use acacia_ui_api::{UIEventId, UIEventPhase};
use acacia_ui_mount::{UIActionQueueExt, UIDocumentStore, UIWorldViews, systems::motion::ui_motion_frame_system};
use acacia_window::{PRIMARY_WINDOW_ID, WindowInputFrames, WindowWheel, WindowWheelPhase, WindowWheelUnit};

use super::css_motion::UIAppHarness;

fn near(actual: f32, expected: f32) -> bool {
    (actual - expected).abs() < 0.1
}

fn scroll_offset(harness: &UIAppHarness, selector: &str) -> [f32; 2] {
    let node = harness.node(selector);
    let world = harness.world();
    let store = world.resource::<UIDocumentStore>();
    UIWorldViews::new(world)
        .tree(store.get(harness.canvas).unwrap())
        .scroll_offset(node)
}

fn scroll_phases(harness: &UIAppHarness, node: Entity) -> Vec<UIEventPhase> {
    harness
        .world()
        .resource::<acacia_events::EngineEventQueue>()
        .current_frame_ui_actions()
        .iter()
        .filter(|r| r.node == node && r.event.event == UIEventId::Scroll)
        .map(|r| r.event.phase)
        .collect()
}

fn attach_demand(harness: &mut UIAppHarness) -> FrameDemand {
    let demand = FrameDemand::new(FrameUpdateMode::OnDemand, FrameRenderMode::OnDemand);
    harness.world_mut().insert_resource(demand.clone());
    harness.world_mut().insert_resource(WindowInputFrames::default());
    demand
}

const SMOOTH_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; }
#viewport { width: 100px; height: 50px; overflow-y: scroll; scroll-behavior: smooth; }
#content { width: 100px; height: 400px; }
</style></head><body><div id="viewport"><div id="content"></div></div></body></html>"#;

const GLIDE_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; }
#viewport { width: 100px; height: 50px; overflow-y: scroll; }
#content { width: 100px; height: 1000px; }
</style></head><body><div id="viewport"><div id="content"></div></div></body></html>"#;

#[test]
fn smooth_programmatic_scroll_runs_on_tween_ui_motion_host() {
    let mut harness = UIAppHarness::new(SMOOTH_DOC);
    let demand = attach_demand(&mut harness);
    let viewport = harness.node("#viewport");

    harness
        .world_mut()
        .resource_mut::<acacia_events::EngineEventQueue>()
        .begin_frame();
    let canvas = harness.canvas;
    let started = harness
        .world_mut()
        .resource_scope::<acacia_events::EngineEventQueue, _>(|world, mut queue| {
            let mut stream = acacia_ui_mount::action_events::UIActionSink::new(&mut queue);
            UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
                acacia_ui_mount::presentation::try_presentation_set_scroll_offset(
                    world,
                    state,
                    Some(&mut stream),
                    canvas,
                    viewport,
                    [0.0, 100.0],
                )
            })
            .unwrap()
        })
        .unwrap();
    assert_eq!(started, Ok(true));
    assert_eq!(scroll_offset(&harness, "#viewport"), [0.0, 0.0]);

    let _ = demand.take_work();
    ui_motion_frame_system(harness.world_mut());
    assert!(demand.has_update_work(), "smooth scroll requests follow-up frames");

    acacia_app::engine::TimeState::of_mut(&mut harness.world_mut().resource_mut::<Time>())
        .advance_before_schedule(Duration::from_secs_f64(0.125));
    let _ = demand.take_work();
    harness
        .world_mut()
        .resource_mut::<acacia_events::EngineEventQueue>()
        .begin_frame();
    ui_motion_frame_system(harness.world_mut());
    let mid = scroll_offset(&harness, "#viewport")[1];
    assert!(near(mid, 75.0), "125ms into 250ms OutQuad smooth scroll: {mid}");
    assert!(demand.has_update_work());

    acacia_app::engine::TimeState::of_mut(&mut harness.world_mut().resource_mut::<Time>())
        .advance_before_schedule(Duration::from_secs_f64(0.2));
    let _ = demand.take_work();
    harness
        .world_mut()
        .resource_mut::<acacia_events::EngineEventQueue>()
        .begin_frame();
    ui_motion_frame_system(harness.world_mut());
    assert_eq!(scroll_offset(&harness, "#viewport"), [0.0, 100.0]);
    assert_eq!(
        scroll_phases(&harness, viewport),
        vec![UIEventPhase::Update, UIEventPhase::End]
    );
    assert!(!demand.has_update_work());
}

#[test]
fn wheel_glide_and_mid_glide_merge_run_on_tween_ui_motion_host() {
    let mut harness = UIAppHarness::new(GLIDE_DOC);
    let demand = attach_demand(&mut harness);
    let viewport = harness.node("#viewport");

    let frame = |harness: &mut UIAppHarness, secs: f64, wheels: &[WindowWheel]| -> bool {
        acacia_app::engine::TimeState::of_mut(&mut harness.world_mut().resource_mut::<Time>())
            .advance_before_schedule(Duration::from_secs_f64(secs));
        let _ = demand.take_work();
        {
            let mut frames = harness.world_mut().resource_mut::<WindowInputFrames>();
            frames.begin_frame();
            frames.drive_pointer(PRIMARY_WINDOW_ID, [20.0, 20.0], &[]);
            for &wheel in wheels {
                frames.drive_wheel(PRIMARY_WINDOW_ID, wheel);
            }
        }
        acacia_ui_input::test_support::route_frame(harness.world_mut());
        ui_motion_frame_system(harness.world_mut());
        demand.has_update_work()
    };

    let notch = WindowWheel {
        unit: WindowWheelUnit::Lines,
        phase: WindowWheelPhase::Moved,
        delta: [0.0, -1.0],
    };

    assert!(frame(&mut harness, 0.125, &[notch]));
    assert_eq!(scroll_offset(&harness, "#viewport"), [0.0, 0.0]);

    assert!(frame(&mut harness, 0.09, &[notch]));
    let from = scroll_offset(&harness, "#viewport")[1];
    assert!(near(from, 45.0), "first glide reached {from}");

    assert!(frame(&mut harness, 0.09, &[]));
    let merged = scroll_offset(&harness, "#viewport")[1];
    assert!(near(merged, 45.0 + 75.0 * 0.75), "merged glide reached {merged}");

    assert!(!frame(&mut harness, 0.1, &[]));
    assert!(near(scroll_offset(&harness, "#viewport")[1], 120.0));
    assert_eq!(
        scroll_phases(&harness, viewport),
        vec![UIEventPhase::Update, UIEventPhase::End]
    );
}
