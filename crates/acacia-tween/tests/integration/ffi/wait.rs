use super::*;
#[cfg(feature = "ffi")]
use acacia_scripting_core::abi::Out;
use acacia_tween::ffi::{TweenSnapshotFfi, acacia_tween_lease_wait};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Signals(Mutex<Vec<(TweenSnapshotFfi, StatusCode)>>);

struct Context {
    signals: Arc<Signals>,
    lease: usize,
}

unsafe extern "C" fn notify(context: *mut u8, snapshot: *const TweenSnapshotFfi) {
    // SAFETY: each successful registration transfers this Box exactly once.
    let context = unsafe { Box::from_raw(context.cast::<Context>()) };
    // SAFETY: native lends a fully initialized snapshot for this call.
    let snapshot = unsafe { *snapshot };
    let mut reread = snapshot;
    // SAFETY: the test retains the lease until both callback and caller return.
    // This also verifies that notification releases the snapshot/observer locks.
    let status = unsafe {
        acacia_tween::ffi::acacia_tween_lease_snapshot(
            context.lease as *const u8,
            Out::from(&mut reread),
        )
    };
    context.signals.0.lock().unwrap().push((snapshot, status));
}

fn context(lease: &Lease, signals: &Arc<Signals>) -> *mut u8 {
    Box::into_raw(Box::new(Context {
        signals: signals.clone(),
        lease: lease.0 as usize,
    }))
    .cast()
}

fn delay() -> serde_json::Value {
    serde_json::json!({"version":1,"nodes":[{"parent":-1,"at":0,"kind":1,"duration":1,
        "settings":{"ease":0,"cycles":1,"cycle_mode":0,"delay":0,"time_scale":1,
        "clock":2,"update_phase":0,"conflict":0}}]})
}

fn assert_signal(signals: &Signals, outcome: acacia_tween::TweenOutcome) {
    let values = signals.0.lock().unwrap();
    assert_eq!(values.len(), 1);
    assert_eq!(values[0].0.outcome, outcome as u8);
    assert_eq!(values[0].1, StatusCode::Ok);
}

#[test]
fn wait_bridge_signals_retirement_and_late_registration_without_dispatch() {
    let mut world = make_world(4);
    enter_world(&mut world, |scope| {
        let lease = Lease::play(&delay(), 701).unwrap();
        let signals = Arc::new(Signals::default());
        let context = context(&lease, &signals);
        assert_eq!(
            // SAFETY: owned context transfers only on success; lease remains retained.
            unsafe { acacia_tween_lease_wait(lease.0, Some(notify), context) },
            StatusCode::Ok
        );
        assert_eq!(Arc::strong_count(&signals), 2);
        assert!(signals.0.lock().unwrap().is_empty());
        assert_eq!(lease.control(4, 0.), StatusCode::Ok);
        assert_signal(&signals, acacia_tween::TweenOutcome::Completed);
        assert_eq!(Arc::strong_count(&signals), 1);
        assert_eq!(
            scope
                .with_mut(|world| TweenPlugin::get_statistics(world))
                .pending_notifications,
            1
        );

        let late = Arc::new(Signals::default());
        let context = self::context(&lease, &late);
        assert_eq!(
            // SAFETY: same owned context/lease contract; already retired signals inline.
            unsafe { acacia_tween_lease_wait(lease.0, Some(notify), context) },
            StatusCode::Ok
        );
        assert_signal(&late, acacia_tween::TweenOutcome::Completed);
        assert_eq!(Arc::strong_count(&late), 1);
        drain();
        assert_signal(&signals, acacia_tween::TweenOutcome::Completed);
    })
    .unwrap();
}

#[test]
fn invalid_or_duplicate_wait_registration_keeps_context_with_caller() {
    let mut world = make_world(4);
    enter_world(&mut world, |_scope| {
        let lease = Lease::play(&delay(), 702).unwrap();
        let signals = Arc::new(Signals::default());
        let first = context(&lease, &signals);
        let rejected = context(&lease, &signals);
        // SAFETY: both contexts are owned Boxes, retained/reclaimed on error.
        unsafe {
            assert_eq!(
                acacia_tween_lease_wait(core::ptr::null(), Some(notify), rejected),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_tween_lease_wait(lease.0, None, rejected),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_tween_lease_wait(lease.0, Some(notify), core::ptr::null_mut()),
                StatusCode::InvalidArgument
            );
            assert_eq!(
                acacia_tween_lease_wait(lease.0, Some(notify), first),
                StatusCode::Ok
            );
            assert_eq!(
                acacia_tween_lease_wait(lease.0, Some(notify), rejected),
                StatusCode::InvalidArgument
            );
            drop(Box::from_raw(rejected.cast::<Context>()));
        }
        assert_eq!(Arc::strong_count(&signals), 2);
        assert_eq!(lease.control(2, 0.), StatusCode::Ok);
        assert_signal(&signals, acacia_tween::TweenOutcome::Killed);
        assert_eq!(Arc::strong_count(&signals), 1);
    })
    .unwrap();
}

#[test]
fn dropping_world_signals_wait_with_a_retained_foreign_lease() {
    let mut world = make_world(4);
    let (_lease, signals) = enter_world(&mut world, |_scope| {
        let lease = Lease::play(&delay(), 703).unwrap();
        let signals = Arc::new(Signals::default());
        let context = context(&lease, &signals);
        assert_eq!(
            // SAFETY: owned context and retained lease outlive world teardown.
            unsafe { acacia_tween_lease_wait(lease.0, Some(notify), context) },
            StatusCode::Ok
        );

        (lease, signals)
    })
    .unwrap();

    drop(world);
    assert_signal(&signals, acacia_tween::TweenOutcome::SessionReset);
    assert_eq!(Arc::strong_count(&signals), 1);
}

#[test]
fn concurrent_retirement_registration_and_world_drop_signal_once() {
    for iteration in 0..64 {
        let mut world = make_world(4);
        let (lease,) = enter_world(&mut world, |_scope| {
            let lease = Lease::play(&delay(), 800 + iteration).unwrap();

            (lease,)
        })
        .unwrap();

        let signals = Arc::new(Signals::default());
        let context = context(&lease, &signals) as usize;
        let pointer = lease.0 as usize;
        let start = &std::sync::Barrier::new(3);
        std::thread::scope(|scope| {
            let registered = scope.spawn(move || {
                start.wait();
                // SAFETY: registration and operation 8 are world-independent;
                // the owning lease stays alive until both threads join.
                unsafe {
                    acacia_tween_lease_wait(pointer as *const u8, Some(notify), context as *mut u8)
                }
            });
            let retired = scope.spawn(move || {
                start.wait();
                // SAFETY: same retained ownership; retirement only reads shared state.
                unsafe { acacia_tween::ffi::acacia_tween_lease_control(pointer as *const u8, 8) }
            });
            start.wait();
            drop(world);
            assert_eq!(registered.join().unwrap(), StatusCode::Ok);
            assert_eq!(retired.join().unwrap(), StatusCode::Ok);
        });
        assert_signal(&signals, acacia_tween::TweenOutcome::SessionReset);
        assert_eq!(Arc::strong_count(&signals), 1);
    }
}
