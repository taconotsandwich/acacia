use super::*;
use acacia_core::engine::window_id_from_raw;

#[test]
fn on_demand_update_is_consumed_once_while_render_waits_for_readiness() {
    use acacia_app::{FrameDemand, FrameExecution, FrameRenderMode, FrameUpdateMode};
    use acacia_window::PRIMARY_WINDOW_ID;
    let demand = FrameDemand::new(FrameUpdateMode::OnDemand, FrameRenderMode::OnDemand);
    let mut windows = windows(&[PRIMARY_WINDOW_ID, window_id_from_raw(1)]);
    assert_eq!(
        select_work(demand.take_work(), &mut windows),
        Some(FrameExecution::UpdateAndRender)
    );
    windows.get_mut(&PRIMARY_WINDOW_ID).unwrap().waiting = true;
    // Another window's surface is ready, so the frame renders for it.
    assert_eq!(
        select_work(demand.take_work(), &mut windows),
        Some(FrameExecution::RenderOnly)
    );
    assert!(windows[&window_id_from_raw(1)].runnable());
    windows.get_mut(&window_id_from_raw(1)).unwrap().presented();
    demand.request_update();
    assert_eq!(
        select_work(demand.take_work(), &mut windows),
        Some(FrameExecution::UpdateOnly)
    );
    assert_eq!(select_work(demand.take_work(), &mut windows), None);
    windows.get_mut(&PRIMARY_WINDOW_ID).unwrap().waiting = false;
    assert_eq!(
        select_work(demand.take_work(), &mut windows),
        Some(FrameExecution::RenderOnly)
    );
    windows.get_mut(&PRIMARY_WINDOW_ID).unwrap().presented();
    assert_eq!(select_work(demand.take_work(), &mut windows), None);
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn repeated_demand_and_resize_preserve_stall_age_until_presented() {
    let mut work = SurfaceWork::default();
    assert_eq!(work.wait_seconds(), 0.0);
    work.request();
    let start = std::time::Instant::now() - std::time::Duration::from_secs(1);
    work.requested_at = Some(start);
    work.request();
    work.reconfigured();
    assert_eq!(work.requested_at, Some(start));
    assert!(work.wait_seconds() >= 1.0);
    work.presented();
    assert_eq!(work.wait_seconds(), 0.0);
    assert!(!work.runnable());
}

#[test]
fn pending_and_unavailable_windows_keep_independent_demand() {
    let mut left = SurfaceWork {
        content_ready: true,
        requested: true,
        waiting: true,
        ..Default::default()
    };
    let mut right = SurfaceWork {
        content_ready: true,
        requested: true,
        ..Default::default()
    };
    assert!(!left.runnable());
    assert!(right.runnable());
    right.requested = false;
    left.occluded = true;
    left.waiting = false;
    assert!(!left.runnable());
    left.minimized = true;
    left.occluded = false;
    assert!(!left.runnable());
    left.minimized = false;
    assert!(left.runnable());
    assert!(!right.runnable());
}

#[test]
fn resize_repolls_but_suspend_still_prevents_rendering() {
    let mut work = SurfaceWork {
        content_ready: true,
        waiting: true,
        suspended: true,
        ..Default::default()
    };
    work.reconfigured();
    assert!(!work.runnable());
    work.suspended = false;
    assert!(!work.runnable());
    work.needs_update = false;
    assert!(work.runnable());
}

use acacia_app::{FrameExecution, FrameWork};
use acacia_core::WindowId;
use acacia_rhi::SurfaceIssue;
use acacia_window::PRIMARY_WINDOW_ID;
use std::collections::BTreeMap;

const RENDER: FrameWork = FrameWork {
    update: false,
    render: true,
    timed: false,
};
/// A loop pass that brings no new work: no input, no timer, no wake.
const IDLE: FrameWork = FrameWork {
    update: false,
    render: false,
    timed: false,
};

#[test]
fn a_new_secondary_waits_for_content_while_the_main_window_keeps_presenting() {
    let secondary = window_id_from_raw(1);
    let mut windows = windows(&[PRIMARY_WINDOW_ID, secondary]);
    windows.insert(secondary, SurfaceWork::default());
    // The primary already has a painted frame; the secondary has only a
    // native surface. Redraws alone must not turn that surface into content.
    windows.get_mut(&PRIMARY_WINDOW_ID).unwrap().presented();
    let mut main_presents = 0;
    let mut secondary_presents = 0;
    for _ in 0..3 {
        select_work(RENDER, &mut windows);
        for (id, state) in &mut windows {
            if state.runnable() {
                if *id == PRIMARY_WINDOW_ID {
                    main_presents += 1;
                } else {
                    secondary_presents += 1;
                }
                state.presented();
            }
        }
    }
    assert_eq!(main_presents, 3, "secondary setup held the main window");
    assert_eq!(secondary_presents, 0, "presented an unpainted secondary");
}

#[test]
fn a_resized_surface_presents_only_after_the_update_that_reflows_it() {
    let mut windows = windows(&[PRIMARY_WINDOW_ID, window_id_from_raw(1)]);
    windows.get_mut(&PRIMARY_WINDOW_ID).unwrap().reconfigured();
    let mut presented = 0;
    // Native redraws can arrive before the next update is due. None may
    // present the old absolute geometry into the newly configured surface.
    for _ in 0..3 {
        if select_work(IDLE, &mut windows).is_some_and(FrameExecution::renders) {
            presented += 1;
            windows.get_mut(&PRIMARY_WINDOW_ID).unwrap().presented();
        }
    }
    assert_eq!(presented, 0, "presented stale layout before the resize update");
    assert_eq!(
        select_work(
            FrameWork {
                update: true,
                render: false,
                timed: false,
            },
            &mut windows
        ),
        Some(FrameExecution::UpdateAndRender)
    );
    windows.get_mut(&PRIMARY_WINDOW_ID).unwrap().presented();
    presented += 1;
    assert_eq!(presented, 1);
    assert_eq!(select_work(IDLE, &mut windows), None);
}

fn windows(ids: &[WindowId]) -> BTreeMap<WindowId, SurfaceWork> {
    ids.iter()
        .map(|id| {
            (
                *id,
                SurfaceWork {
                    content_ready: true,
                    ..Default::default()
                },
            )
        })
        .collect()
}

#[test]
fn prepared_content_consumes_retained_demand_without_another_request() {
    let secondary = window_id_from_raw(1);
    let mut windows = BTreeMap::from([(secondary, SurfaceWork::default())]);
    assert_eq!(select_work(RENDER, &mut windows), None);
    assert!(windows[&secondary].requested);
    windows.get_mut(&secondary).unwrap().content_ready = true;
    assert_eq!(select_work(IDLE, &mut windows), Some(FrameExecution::RenderOnly));
    windows.get_mut(&secondary).unwrap().presented();
    assert_eq!(select_work(IDLE, &mut windows), None);
}

#[test]
fn an_unregistered_hidden_secondary_can_paint_its_first_frame() {
    let secondary = window_id_from_raw(1);
    let world = acacia_ecs::World::new();
    let mut windows = BTreeMap::from([(
        secondary,
        SurfaceWork {
            occluded: true,
            ..Default::default()
        },
    )]);
    refresh_content_readiness(&world, &mut windows);
    assert_eq!(select_work(RENDER, &mut windows), Some(FrameExecution::RenderOnly));
    assert!(windows[&secondary].runnable());
    let state = windows.get_mut(&secondary).unwrap();
    state.presented();
    state.occluded = true;
    refresh_content_readiness(&world, &mut windows);
    assert_eq!(
        select_work(RENDER, &mut windows),
        None,
        "normal occlusion must apply after the first present"
    );
}

#[test]
fn deferred_content_keeps_hidden_acquisition_idle_until_ready() {
    use acacia_window::WindowPreparation;

    let secondary = window_id_from_raw(1);
    let mut world = acacia_ecs::World::new();
    let mut preparation = WindowPreparation::default();
    preparation.defer(secondary, |_, _| false);
    world.insert_resource(preparation);
    let mut windows = BTreeMap::from([(
        secondary,
        SurfaceWork {
            occluded: true,
            ..Default::default()
        },
    )]);
    refresh_content_readiness(&world, &mut windows);
    assert_eq!(select_work(RENDER, &mut windows), None);
    world.resource_mut::<WindowPreparation>().defer(secondary, |_, _| true);
    refresh_content_readiness(&world, &mut windows);
    assert_eq!(select_work(IDLE, &mut windows), Some(FrameExecution::RenderOnly));
}

/// Runs one loop pass in which every window that draws fails to acquire
/// its frame, as `acquire_window_frames` sees it. True when the pass drew.
fn failing_pass(work: FrameWork, windows: &mut BTreeMap<WindowId, SurfaceWork>) -> bool {
    let Some(execution) = select_work(work, windows) else {
        return false;
    };
    for state in windows.values_mut().filter(|state| state.runnable()) {
        state.acquire_failed();
    }
    execution.renders()
}

#[test]
fn an_out_of_date_surface_is_reconfigured_and_draws_on_the_next_frame() {
    assert_eq!(
        SurfaceRecovery::for_issue(Some(SurfaceIssue::Outdated)),
        SurfaceRecovery::Reconfigure
    );
    let mut windows = windows(&[PRIMARY_WINDOW_ID, window_id_from_raw(1)]);
    assert!(failing_pass(RENDER, &mut windows));
    // No input arrives: the next pass draws every window again.
    assert_eq!(select_work(IDLE, &mut windows), Some(FrameExecution::RenderOnly));
    for state in windows.values_mut() {
        state.presented();
    }
    assert_eq!(select_work(IDLE, &mut windows), None);
    // A later failure gets its own frame again once the window presented.
    assert!(failing_pass(RENDER, &mut windows));
    assert!(windows.values().all(SurfaceWork::runnable));
}

#[test]
fn a_lost_surface_is_recreated_and_draws_on_the_next_frame() {
    assert_eq!(
        SurfaceRecovery::for_issue(Some(SurfaceIssue::Lost)),
        SurfaceRecovery::Recreate
    );
    let mut windows = windows(&[PRIMARY_WINDOW_ID]);
    assert!(failing_pass(RENDER, &mut windows));
    assert_eq!(select_work(IDLE, &mut windows), Some(FrameExecution::RenderOnly));
    windows.get_mut(&PRIMARY_WINDOW_ID).unwrap().presented();
    assert_eq!(select_work(IDLE, &mut windows), None);
    // A surface that cannot be created again asks for no retry frame.
    assert!(failing_pass(RENDER, &mut windows));
    windows.get_mut(&PRIMARY_WINDOW_ID).unwrap().surface_gone();
    assert_eq!(select_work(IDLE, &mut windows), None);
}

#[test]
fn a_timed_out_surface_is_kept_and_retried_on_a_later_frame() {
    for issue in [Some(SurfaceIssue::Timeout), Some(SurfaceIssue::OutOfMemory), None] {
        assert_eq!(SurfaceRecovery::for_issue(issue), SurfaceRecovery::Retry);
    }
    let mut windows = windows(&[PRIMARY_WINDOW_ID]);
    assert!(failing_pass(RENDER, &mut windows));
    assert_eq!(select_work(IDLE, &mut windows), Some(FrameExecution::RenderOnly));
}

#[test]
fn a_persistent_acquire_error_asks_for_no_endless_frames() {
    let mut windows = windows(&[PRIMARY_WINDOW_ID, window_id_from_raw(1)]);
    let mut drawn = usize::from(failing_pass(RENDER, &mut windows));
    drawn += (0..100).filter(|_| failing_pass(IDLE, &mut windows)).count();
    // The frame the app asked for and its one retry, then nothing.
    assert_eq!(drawn, 2);
    assert!(!windows.values().any(SurfaceWork::runnable));
    assert_eq!(windows[&PRIMARY_WINDOW_ID].wait_seconds(), 0.0);
    // New work tries again, and stops again.
    let mut drawn = usize::from(failing_pass(RENDER, &mut windows));
    drawn += (0..100).filter(|_| failing_pass(IDLE, &mut windows)).count();
    assert_eq!(drawn, 2);
}

#[test]
fn a_frame_that_acquires_normally_draws_once() {
    let mut windows = windows(&[PRIMARY_WINDOW_ID, window_id_from_raw(1)]);
    assert_eq!(select_work(RENDER, &mut windows), Some(FrameExecution::RenderOnly));
    for state in windows.values_mut() {
        assert!(state.runnable());
        state.presented();
    }
    assert_eq!(select_work(IDLE, &mut windows), None);
    assert!(!windows.values().any(SurfaceWork::runnable));
}

#[test]
fn a_window_asked_for_alone_is_the_only_one_drawn() {
    let [first, second] = [window_id_from_raw(0), window_id_from_raw(1)];
    let mut windows = windows(&[first, second]);
    let runnable = |windows: &BTreeMap<WindowId, SurfaceWork>| -> Vec<WindowId> {
        windows
            .iter()
            .filter(|(_, work)| work.runnable())
            .map(|(id, _)| *id)
            .collect()
    };

    request_windows(&[second.value()].into(), false, &mut windows);
    assert_eq!(runnable(&windows), [second]);
    windows.get_mut(&second).unwrap().presented();
    assert_eq!(runnable(&windows), []);

    request_windows(&[7].into(), true, &mut windows);
    assert_eq!(runnable(&windows), [], "the window asked for has gone");
}

#[test]
fn a_scene_is_drawn_with_every_window_when_one_is_asked_for() {
    let [first, second] = [window_id_from_raw(0), window_id_from_raw(1)];
    let mut windows = windows(&[first, second]);

    request_windows(&[second.value()].into(), true, &mut windows);

    assert!(windows.values().all(SurfaceWork::runnable));
}

struct Cameras;

impl acacia_render::RenderPipelineCallback for Cameras {
    fn render_frame(
        &self,
        _: &mut acacia_render::AcaciaRenderPipelineFrame<'_>,
    ) -> Result<(), acacia_render::RenderPipelineOverrideError> {
        Ok(())
    }
}

#[test]
fn a_reported_event_or_a_due_deadline_draws_the_scene_again() {
    const DUE: FrameWork = FrameWork {
        update: true,
        render: false,
        timed: true,
    };
    let mut world = acacia_ecs::World::new();
    // Without a camera, each window asks for its own changes.
    assert!(!redraws_scene(DUE, true, &world));

    world.insert_resource(acacia_render::RenderPipelineHost::new(std::sync::Arc::new(Cameras)));
    assert!(redraws_scene(DUE, false, &world));
    assert!(redraws_scene(IDLE, true, &world));
    assert!(!redraws_scene(IDLE, false, &world));
    assert!(!redraws_scene(FrameWork { timed: false, ..DUE }, false, &world));
}
