use super::*;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

struct ThreadBound {
    thread: std::thread::ThreadId,
    dropped: Arc<AtomicBool>,
    _not_send: Rc<()>,
}

#[test]
fn an_owner_may_cross_a_caught_panic() {
    fn unwind_safe<T: UnwindSafe + RefUnwindSafe>() {}
    unwind_safe::<ThreadOwner>();
}

#[test]
fn scheduled_service_runs_on_its_owner_and_shutdown_cancels_the_deadline() {
    let (events, incoming) = crossbeam_channel::bounded(1);
    let (report, observed) = crossbeam_channel::bounded(1);
    let (owner, (), requests) = ThreadOwner::spawn_event_service(
        "test-owner-timer",
        move || Ok(((std::thread::current().id(), false), (), incoming)),
        |_, (): ()| {},
        move |(thread, pending), event: Option<std::time::Duration>| {
            assert_eq!(*thread, std::thread::current().id());
            if let Some(delay) = event {
                *pending = true;
                return Some(std::time::Instant::now() + delay);
            }
            if std::mem::take(pending) {
                report.send(()).unwrap();
            }
            None
        },
    )
    .unwrap();
    drop(requests);
    events.send(std::time::Duration::from_millis(10)).unwrap();
    observed.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    events.send(std::time::Duration::from_secs(3600)).unwrap();
    drop(owner);
    assert!(observed.recv_timeout(std::time::Duration::from_secs(1)).is_err());
    assert!(events.send(std::time::Duration::ZERO).is_err());
}

impl Drop for ThreadBound {
    fn drop(&mut self) {
        assert_eq!(self.thread, std::thread::current().id());
        self.dropped.store(true, Ordering::Release);
    }
}

#[test]
fn event_service_keeps_handling_notifications_after_its_request_sender_is_dropped() {
    let (send_event, events) = crossbeam_channel::bounded(1);
    let (report, observed) = crossbeam_channel::bounded(1);
    let (owner, (), requests) = ThreadOwner::spawn_event_service(
        "test-session-events",
        move || Ok((std::thread::current().id(), (), events)),
        |_, (): ()| {},
        move |creator, event| {
            assert_eq!(*creator, std::thread::current().id());
            if let Some(event) = event {
                report.send(event).unwrap();
            }
            None
        },
    )
    .unwrap();
    drop(requests);
    send_event.send(42u32).unwrap();
    assert_eq!(observed.recv_timeout(std::time::Duration::from_secs(5)).unwrap(), 42);
    drop(owner);
    assert!(send_event.send(0).is_err());
}

#[test]
fn owner_releases_thread_bound_resource_before_shutdown_returns() {
    let dropped = Arc::new(AtomicBool::new(false));
    let observed = Arc::clone(&dropped);
    let (owner, thread) = ThreadOwner::spawn("test-owner", move || {
        let thread = std::thread::current().id();
        Ok((
            ThreadBound {
                thread,
                dropped,
                _not_send: Rc::new(()),
            },
            thread,
        ))
    })
    .unwrap();
    assert_ne!(thread, std::thread::current().id());
    assert!(!observed.load(Ordering::Acquire));
    drop(owner);
    assert!(observed.load(Ordering::Acquire));
}

#[test]
fn failed_initialization_returns_its_error_and_releases_partial_resources() {
    let dropped = Arc::new(AtomicBool::new(false));
    let observed = Arc::clone(&dropped);
    let result = ThreadOwner::spawn::<ThreadBound, ()>("test-owner", move || {
        let _partial = ThreadBound {
            thread: std::thread::current().id(),
            dropped,
            _not_send: Rc::new(()),
        };
        Err(crate::output::OutputError::Platform("device unavailable".into()))
    });
    assert!(matches!(
        result,
        Err(ThreadOwnerError::Initialize(ref error))
            if matches!(
                error.downcast_ref::<crate::output::OutputError>(),
                Some(crate::output::OutputError::Platform(message)) if message == "device unavailable"
            )
    ));
    assert!(observed.load(Ordering::Acquire));
}

#[test]
fn failed_startup_preserves_structured_memory_budget_errors() {
    let result = ThreadOwner::spawn_event_service(
        "test-budget-admission",
        || {
            Err::<((), (), crossbeam_channel::Receiver<()>), _>(Box::new(acacia_audio_core::AudioError::MemoryBudget {
                category: Some(acacia_audio_core::AudioMemoryCategory::Streams),
                requested: 4096,
                available: 1024,
            }))
        },
        |_: &mut (), (): ()| {},
        |_, _: Option<()>| None,
    );
    assert!(matches!(
        result,
        Err(ThreadOwnerError::Initialize(ref error))
            if matches!(
                error.downcast_ref::<acacia_audio_core::AudioError>(),
                Some(acacia_audio_core::AudioError::MemoryBudget {
                    category: Some(acacia_audio_core::AudioMemoryCategory::Streams),
                    requested: 4096,
                    available: 1024,
                })
            )
    ));
}

#[test]
fn service_requests_preserve_thread_bound_state_across_a_failed_operation() {
    type Request = (bool, std::sync::mpsc::SyncSender<Result<usize, &'static str>>);
    let dropped = Arc::new(AtomicBool::new(false));
    let observed = dropped.clone();
    let (owner, thread, requests) = ThreadOwner::spawn_service(
        "test-device-service",
        move || {
            let thread = std::thread::current().id();
            Ok((
                (
                    ThreadBound {
                        thread,
                        dropped,
                        _not_send: Rc::new(()),
                    },
                    0usize,
                ),
                thread,
            ))
        },
        |(bound, count), (succeed, reply): Request| {
            assert_eq!(bound.thread, std::thread::current().id());
            let result = if succeed {
                *count += 1;
                Ok(*count)
            } else {
                Err("device failed")
            };
            reply.send(result).unwrap();
        },
    )
    .unwrap();
    assert_ne!(thread, std::thread::current().id());
    for (succeed, expected) in [(true, Ok(1)), (false, Err("device failed")), (true, Ok(2))] {
        let (reply, response) = std::sync::mpsc::sync_channel(1);
        requests.send((succeed, reply)).unwrap();
        assert_eq!(
            response.recv_timeout(std::time::Duration::from_secs(5)).unwrap(),
            expected
        );
    }
    assert!(!observed.load(Ordering::Acquire));
    drop(owner);
    assert!(observed.load(Ordering::Acquire));
}

#[test]
#[ignore = "requires a real default audio output device"]
fn repeated_device_ownership_stops_callbacks_and_releases_playing_sources() {
    crate::output::workload::smoke_device_ownership();
}
