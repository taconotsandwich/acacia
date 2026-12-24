use alloc::sync::Arc;
use core::sync::atomic::{AtomicUsize, Ordering};
use core::time::Duration;

use super::*;

const NO_WORK: FrameWork = FrameWork {
    update: false,
    render: false,
    timed: false,
};
const ONE_UPDATE: FrameWork = FrameWork {
    update: true,
    render: false,
    timed: false,
};

fn idle_on_demand() -> FrameDemand {
    let demand = FrameDemand::new(FrameUpdateMode::OnDemand, FrameRenderMode::OnDemand);
    demand.take_work();
    demand
}

fn count_wakes(demand: &FrameDemand) -> Arc<AtomicUsize> {
    let wake_count = Arc::new(AtomicUsize::new(0));
    let observed = wake_count.clone();
    demand.set_waker(move || {
        observed.fetch_add(1, Ordering::Relaxed);
    });
    wake_count
}

#[test]
fn initial_frame_is_requested_for_every_policy() {
    let demand = FrameDemand::new(FrameUpdateMode::OnDemand, FrameRenderMode::OnDemand);

    assert_eq!(
        demand.take_work(),
        FrameWork {
            update: true,
            render: true,
            timed: false,
        }
    );
    assert_eq!(
        demand.take_work(),
        FrameWork {
            update: false,
            render: false,
            timed: false,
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
            timed: false,
        }
    );

    demand.request_render();
    assert_eq!(
        demand.take_work(),
        FrameWork {
            update: false,
            render: true,
            timed: false,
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
            timed: false,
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
            timed: false,
        }
    );
}

#[test]
fn idle_on_demand_host_has_no_work_and_no_deadline() {
    let demand = idle_on_demand();

    assert!(!demand.has_update_work());
    assert!(!demand.has_render_work());
    assert_eq!(demand.time_until_timed_update(), None);
    assert_eq!(demand.take_work(), NO_WORK);
}

#[test]
fn timed_request_waits_for_its_deadline() {
    let demand = idle_on_demand();

    demand.request_update_after(Duration::from_secs(60));

    assert!(!demand.has_update_work());
    assert!(!demand.has_render_work());
    assert_eq!(demand.take_work(), NO_WORK);
    let remaining = demand
        .time_until_timed_update()
        .expect("a timed request stays pending until its deadline");
    assert!(remaining > Duration::from_secs(59));
    assert!(remaining <= Duration::from_secs(60));
}

#[test]
fn due_timed_request_becomes_one_update() {
    let demand = idle_on_demand();

    demand.request_update_after(Duration::from_millis(1));
    std::thread::sleep(Duration::from_millis(5));

    assert_eq!(demand.time_until_timed_update(), Some(Duration::ZERO));
    assert!(demand.has_update_work());
    assert!(!demand.has_render_work());
    let answers_the_deadline = FrameWork {
        timed: true,
        ..ONE_UPDATE
    };
    assert_eq!(demand.take_work(), answers_the_deadline);
    assert_eq!(demand.time_until_timed_update(), None);
    assert_eq!(demand.take_work(), NO_WORK);
}

#[test]
fn due_timed_request_is_not_untimed_work() {
    let demand = idle_on_demand();

    demand.request_update_after(Duration::from_millis(1));
    std::thread::sleep(Duration::from_millis(5));
    assert!(demand.has_update_work());
    assert!(!demand.has_untimed_update_work());

    demand.request_update();
    assert!(demand.has_untimed_update_work());
    demand.take_work();
    assert!(!demand.has_untimed_update_work());

    demand.set_update_mode(FrameUpdateMode::Continuous);
    assert!(demand.has_untimed_update_work());
}

#[test]
fn earliest_timed_request_wins_and_wakes_the_host() {
    let demand = idle_on_demand();
    let wakes = count_wakes(&demand);

    demand.request_update_after(Duration::from_secs(60));
    assert_eq!(wakes.load(Ordering::Relaxed), 1);

    demand.request_update_after(Duration::from_secs(120));
    assert_eq!(wakes.load(Ordering::Relaxed), 1);
    assert!(
        demand
            .time_until_timed_update()
            .is_some_and(|remaining| remaining <= Duration::from_secs(60))
    );

    demand.request_update_after(Duration::from_secs(30));
    assert_eq!(wakes.load(Ordering::Relaxed), 2);
    assert!(
        demand
            .time_until_timed_update()
            .is_some_and(|remaining| remaining <= Duration::from_secs(30))
    );
}

#[test]
fn zero_delay_requests_an_update_now() {
    let demand = idle_on_demand();

    demand.request_update_after(Duration::ZERO);

    assert_eq!(demand.time_until_timed_update(), None);
    assert_eq!(demand.take_work(), ONE_UPDATE);
}

#[test]
fn a_window_asked_for_alone_is_taken_once_and_asks_for_no_other() {
    let demand = idle_on_demand();
    let wakes = count_wakes(&demand);

    demand.request_window_render(3);
    demand.request_window_render(1);
    demand.request_window_render(3);
    assert_eq!(
        wakes.load(Ordering::Relaxed),
        2,
        "a window already asked for wakes nothing"
    );
    assert!(demand.has_render_work());
    assert!(!demand.has_update_work());

    assert_eq!(demand.take_work(), NO_WORK, "no other window is asked for");
    assert_eq!(demand.take_window_renders().into_iter().collect::<Vec<_>>(), [1, 3]);
    assert!(!demand.has_render_work());
    assert!(demand.take_window_renders().is_empty());
}

#[test]
fn a_continuous_host_is_not_woken_for_one_window() {
    let demand = FrameDemand::new(FrameUpdateMode::OnDemand, FrameRenderMode::Continuous);
    let wakes = count_wakes(&demand);

    demand.request_window_render(1);

    assert_eq!(wakes.load(Ordering::Relaxed), 0);
}

#[test]
fn task_waker_requests_an_update() {
    let demand = idle_on_demand();
    let wakes = count_wakes(&demand);
    let waker = demand.waker();

    waker.wake_by_ref();
    assert_eq!(wakes.load(Ordering::Relaxed), 1);
    assert_eq!(demand.take_work(), ONE_UPDATE);

    waker.wake();
    assert_eq!(wakes.load(Ordering::Relaxed), 2);
    assert_eq!(demand.take_work(), ONE_UPDATE);
}

#[test]
fn switching_to_a_continuous_mode_wakes_the_host_once() {
    let demand = idle_on_demand();
    let wakes = count_wakes(&demand);

    demand.set_render_mode(FrameRenderMode::Continuous);
    assert_eq!(wakes.load(Ordering::Relaxed), 1);
    demand.set_render_mode(FrameRenderMode::Continuous);
    demand.set_render_mode(FrameRenderMode::OnDemand);
    assert_eq!(wakes.load(Ordering::Relaxed), 1);

    demand.set_update_mode(FrameUpdateMode::Continuous);
    assert_eq!(wakes.load(Ordering::Relaxed), 2);
    demand.set_update_mode(FrameUpdateMode::Continuous);
    demand.set_update_mode(FrameUpdateMode::OnDemand);
    assert_eq!(wakes.load(Ordering::Relaxed), 2);
}
