use super::*;
use crate::capacity::CallbackBudget;
use std::{
    future::Future,
    pin::Pin,
    sync::Barrier,
    task::{Context, Poll, Waker},
};

const OUTCOMES: [TweenOutcome; 8] = [
    TweenOutcome::Completed,
    TweenOutcome::Killed,
    TweenOutcome::Canceled,
    TweenOutcome::Replaced,
    TweenOutcome::TargetDestroyed,
    TweenOutcome::BindingInvalidated,
    TweenOutcome::SessionReset,
    TweenOutcome::ConflictRejected,
];

/// The result a wait resolved to. Panics if its playback has not retired.
pub(crate) fn settled(wait: &mut TweenWait) -> TweenResult {
    match Pin::new(wait).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(Some(result)) => result,
        Poll::Ready(None) => panic!("this wait was taken after its playback retired"),
        Poll::Pending => panic!("this playback has not retired"),
    }
}

fn lease() -> Arc<PlaybackLease> {
    Arc::new(PlaybackLease::new(
        TweenSnapshot {
            id: TweenId::new(
                1,
                SlotId {
                    index: 0,
                    generation: 1,
                },
            ),
            state: TweenPlaybackState::Pending,
            duration: 2.,
            ..Default::default()
        },
        CallbackBudget::new(4),
    ))
}

fn progressed(mut snapshot: TweenSnapshot, state: TweenPlaybackState) -> TweenSnapshot {
    snapshot.state = state;
    snapshot.elapsed = 1.;
    snapshot.duration = 4.;
    snapshot.progress = 0.25;
    snapshot.cycle_progress = 0.5;
    snapshot.is_reversing = true;
    snapshot.completed_cycles = 3;
    snapshot.time_scale = 2.;
    snapshot
}

#[test]
fn in_flight_snapshot_store_cannot_overwrite_a_terminal_result() {
    for outcome in OUTCOMES {
        let lease = lease();
        let mut wait = lease.wait(None).unwrap();
        let mut context = Context::from_waker(Waker::noop());
        assert_eq!(Pin::new(&mut wait).poll(&mut context), Poll::Pending);
        let read = Barrier::new(2);
        let retired = Barrier::new(2);
        let terminal = std::thread::scope(|scope| {
            scope.spawn(|| {
                let stale = progressed(lease.snapshot(), TweenPlaybackState::Playing);
                read.wait();
                retired.wait();
                lease.store(stale);
            });
            read.wait();
            let result = lease.terminate(outcome);
            let terminal = lease.snapshot();
            let ready = Pin::new(&mut wait).poll(&mut context);
            retired.wait();
            assert_eq!(terminal.result, Some(result));
            assert_eq!(ready, Poll::Ready(Some(result)));
            terminal
        });
        assert_eq!(lease.snapshot(), terminal, "{outcome:?}");
        assert_eq!(terminal.state, TweenPlaybackState::Terminated);
        assert_eq!(
            Pin::new(&mut wait).poll(&mut context),
            Poll::Ready(terminal.result)
        );
    }
}

#[test]
fn updates_based_on_a_terminal_snapshot_cannot_change_its_metadata() {
    for outcome in OUTCOMES {
        let lease = lease();
        let active = progressed(lease.snapshot(), TweenPlaybackState::Playing);
        lease.store(active);
        assert_eq!(lease.snapshot(), active);
        let result = lease.terminate(outcome);
        let terminal = lease.snapshot();
        for state in [TweenPlaybackState::Playing, TweenPlaybackState::Paused] {
            let mut update = progressed(lease.snapshot(), state);
            update.elapsed = 2.;
            update.duration = 8.;
            update.progress = 0.75;
            update.cycle_progress = 1.;
            update.is_reversing = false;
            update.completed_cycles = 4;
            update.time_scale = 0.5;
            lease.store(update);
            assert_eq!(lease.snapshot(), terminal, "{outcome:?}, {state:?}");
        }
        assert_eq!(lease.terminate(TweenOutcome::SessionReset), result);
        assert_eq!(lease.snapshot(), terminal);
    }
}
