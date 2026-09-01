use alloc::sync::Arc;
use core::sync::atomic::{AtomicUsize, Ordering};

use super::*;

#[test]
fn initial_frame_is_requested_for_every_policy() {
    let demand = FrameDemand::new(FrameUpdateMode::OnDemand, FrameRenderMode::OnDemand);

    assert_eq!(
        demand.take_work(),
        FrameWork {
            update: true,
            render: true,
        }
    );
    assert_eq!(
        demand.take_work(),
        FrameWork {
            update: false,
            render: false,
        }
    );
}

#[test]
fn update_and_render_requests_are_independent() {
    let demand = FrameDemand::new(FrameUpdateMode::OnDemand, FrameRenderMode::OnDemand);
    demand.take_work();

    demand.request_update();
    assert_eq!(
        demand.take_work(),
        FrameWork {
            update: true,
            render: false,
        }
    );

    demand.request_render();
    assert_eq!(
        demand.take_work(),
        FrameWork {
            update: false,
            render: true,
        }
    );
}

#[test]
fn continuous_modes_do_not_consume_the_other_request() {
    let demand = FrameDemand::new(FrameUpdateMode::Continuous, FrameRenderMode::OnDemand);

    assert!(demand.take_work().render);
    let work = demand.take_work();
    assert!(work.update);
    assert!(!work.render);

    demand.set_update_mode(FrameUpdateMode::OnDemand);
    demand.request_render();
    assert_eq!(
        demand.take_work(),
        FrameWork {
            update: false,
            render: true,
        }
    );
}

#[test]
fn clones_share_requests_and_wake_the_host_once() {
    let demand = FrameDemand::new(FrameUpdateMode::OnDemand, FrameRenderMode::OnDemand);
    demand.take_work();
    let wake_count = Arc::new(AtomicUsize::new(0));
    let observed = wake_count.clone();
    demand.set_waker(move || {
        observed.fetch_add(1, Ordering::Relaxed);
    });
    let initial_wakes = wake_count.load(Ordering::Relaxed);

    let worker_handle = demand.clone();
    worker_handle.request_frame();
    worker_handle.request_frame();

    assert_eq!(wake_count.load(Ordering::Relaxed), initial_wakes + 1);
    assert_eq!(
        demand.take_work(),
        FrameWork {
            update: true,
            render: true,
        }
    );
}
