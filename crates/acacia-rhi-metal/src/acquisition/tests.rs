use super::*;
use std::{sync::mpsc, task::Wake, time::Duration};

struct Notify(mpsc::Sender<()>);
impl Wake for Notify {
    fn wake(self: Arc<Self>) {
        let _ = self.0.send(());
    }
}

fn notification() -> (Waker, mpsc::Receiver<()>) {
    let (tx, rx) = mpsc::channel();
    (Waker::from(Arc::new(Notify(tx))), rx)
}

#[test]
fn blocked_acquisition_is_bounded_and_wakes_latest_caller() {
    let (started, starts) = mpsc::channel();
    let (release, gate) = mpsc::channel();
    let worker = Acquisition::new(move |request: u32| {
        started.send(request).unwrap();
        gate.recv().unwrap();
        Ok(request)
    })
    .unwrap();
    let (old, old_wake) = notification();
    let (new, new_wake) = notification();
    assert!(worker.poll(7, &old).unwrap().is_pending());
    assert_eq!(starts.recv_timeout(Duration::from_secs(2)).unwrap(), 7);
    for _ in 0..100 {
        assert!(worker.poll(7, &new).unwrap().is_pending());
    }
    assert!(starts.try_recv().is_err());
    release.send(()).unwrap();
    new_wake.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(old_wake.try_recv().is_err());
    assert_eq!(worker.poll(7, &new).unwrap(), Poll::Ready(7));
    assert!(starts.try_recv().is_err());
}

#[test]
fn reconfiguration_discards_stale_result_and_only_acquires_latest_generation() {
    let (started, starts) = mpsc::channel();
    let (release, gate) = mpsc::channel();
    let worker = Acquisition::new(move |request: u32| {
        started.send(request).unwrap();
        gate.recv().unwrap();
        Ok(request)
    })
    .unwrap();
    let (waker, wake) = notification();
    assert!(worker.poll(1, &waker).unwrap().is_pending());
    assert_eq!(starts.recv_timeout(Duration::from_secs(2)).unwrap(), 1);
    worker.invalidate();
    assert!(worker.poll(2, &waker).unwrap().is_pending());
    worker.invalidate();
    assert!(worker.poll(3, &waker).unwrap().is_pending());
    release.send(()).unwrap();
    assert_eq!(starts.recv_timeout(Duration::from_secs(2)).unwrap(), 3);
    assert!(wake.try_recv().is_err());
    release.send(()).unwrap();
    wake.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(worker.poll(3, &waker).unwrap(), Poll::Ready(3));
}

#[test]
fn stop_does_not_join_blocked_worker_and_releases_its_resources_after_return() {
    struct Released(mpsc::Sender<()>);
    impl Drop for Released {
        fn drop(&mut self) {
            let _ = self.0.send(());
        }
    }
    let (released, dropped) = mpsc::channel();
    let target = Released(released);
    let (started, starts) = mpsc::channel();
    let (release, gate) = mpsc::channel();
    let worker = Acquisition::new(move |_: ()| {
        let _retain = &target;
        started.send(()).unwrap();
        gate.recv().unwrap();
        Ok(())
    })
    .unwrap();
    let (waker, wake) = notification();
    assert!(worker.poll((), &waker).unwrap().is_pending());
    starts.recv_timeout(Duration::from_secs(2)).unwrap();
    worker.stop();
    assert!(worker.poll((), &waker).is_err());
    drop(worker);
    assert!(dropped.try_recv().is_err());
    release.send(()).unwrap();
    dropped.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(wake.try_recv().is_err());
}

#[test]
fn native_error_is_delivered_once_then_next_poll_retries() {
    let mut attempt = 0;
    let worker = Acquisition::new(move |_: ()| {
        attempt += 1;
        if attempt == 1 {
            Err(RhiError::Surface(acacia_rhi::SurfaceIssue::Timeout))
        } else {
            Ok(attempt)
        }
    })
    .unwrap();
    let (waker, wake) = notification();
    assert!(worker.poll((), &waker).unwrap().is_pending());
    wake.recv_timeout(Duration::from_secs(2)).unwrap();
    assert!(worker.poll((), &waker).is_err());
    assert!(worker.poll((), &waker).unwrap().is_pending());
    wake.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(worker.poll((), &waker).unwrap(), Poll::Ready(2));
}
