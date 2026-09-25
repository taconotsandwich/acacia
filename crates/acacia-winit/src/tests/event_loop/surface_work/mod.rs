use super::*;

#[test]
fn on_demand_update_is_consumed_once_while_render_waits_for_readiness() {
    use acacia_app::{FrameDemand, FrameExecution, FrameRenderMode, FrameUpdateMode};
    use acacia_window::{WindowId, PRIMARY_WINDOW_ID};
    let demand = FrameDemand::new(FrameUpdateMode::OnDemand, FrameRenderMode::OnDemand);
    let mut windows = std::collections::BTreeMap::from([
        (PRIMARY_WINDOW_ID, SurfaceWork::default()),
        (WindowId(1), SurfaceWork::default()),
    ]);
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
    assert!(windows[&WindowId(1)].runnable());
    windows.get_mut(&WindowId(1)).unwrap().presented();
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
        requested: true,
        waiting: true,
        ..Default::default()
    };
    let mut right = SurfaceWork {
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
        waiting: true,
        suspended: true,
        ..Default::default()
    };
    work.reconfigured();
    assert!(!work.runnable());
    work.suspended = false;
    assert!(work.runnable());
}
