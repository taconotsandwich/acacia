use std::{sync::mpsc, time::Duration};

use super::super::notify::{Event, EventKind, event::CreateKind};
use super::super::{DebouncedEvent, Message, tests::told};
use super::*;

const QUIET: Duration = Duration::from_millis(150);
const PATIENCE: Duration = Duration::from_secs(5);

fn created(path: &str, at: Instant) -> DebouncedEvent {
    let mut event = Event::new(EventKind::Create(CreateKind::File));
    event.paths = vec![path.into()];
    DebouncedEvent::new(event, at)
}

struct Fixture {
    sender: mpsc::Sender<Message>,
    pending: Arc<Mutex<PendingEvents>>,
    settler: Settler,
    wakes: mpsc::Receiver<()>,
}

fn fixture() -> Fixture {
    let (sender, receiver) = mpsc::channel();
    let pending = Arc::new(Mutex::new(PendingEvents::new(receiver, QUIET)));
    let (waker, wakes) = told();
    pending.lock().unwrap().set_waker(waker);
    let settler = Settler::spawn(pending.clone()).unwrap();
    Fixture {
        sender,
        pending,
        settler,
        wakes,
    }
}

#[test]
fn a_wait_ends_at_its_time_when_nothing_is_raised() {
    let signal = Signal::default();
    let until = Instant::now() + Duration::from_millis(100);
    assert!(signal.wait(Some(until)));
    assert!(Instant::now() >= until);
}

#[test]
fn a_raise_ends_one_wait_ahead_of_its_time() {
    let signal = Signal::default();
    signal.raise();
    let far = Instant::now() + PATIENCE;
    assert!(signal.wait(Some(far)));
    assert!(Instant::now() < far);
    let until = Instant::now() + Duration::from_millis(100);
    assert!(signal.wait(Some(until)));
    assert!(Instant::now() >= until, "the first wait took the raise");
}

#[test]
fn a_wait_with_no_time_sleeps_until_the_raise() {
    let signal = Arc::new(Signal::default());
    let (done, waited) = mpsc::channel();
    let waiting = signal.clone();
    let thread = std::thread::spawn(move || done.send(waiting.wait(None)).unwrap());
    assert_eq!(
        waited.recv_timeout(Duration::from_millis(200)),
        Err(mpsc::RecvTimeoutError::Timeout)
    );
    signal.raise();
    assert_eq!(waited.recv_timeout(PATIENCE), Ok(true));
    thread.join().unwrap();
}

#[test]
fn a_stop_ends_a_wait_and_every_wait_after_it() {
    let signal = Arc::new(Signal::default());
    let (done, waited) = mpsc::channel();
    let waiting = signal.clone();
    let thread = std::thread::spawn(move || done.send(waiting.wait(None)).unwrap());
    signal.stop();
    assert_eq!(waited.recv_timeout(PATIENCE), Ok(false));
    thread.join().unwrap();
    signal.raise();
    let far = Instant::now() + PATIENCE;
    assert!(!signal.wait(Some(far)));
    assert!(Instant::now() < far);
}

#[test]
fn a_held_event_wakes_the_waker_when_its_quiet_period_ends() {
    let fixture = fixture();
    let seen = Instant::now();
    fixture
        .sender
        .send(Message::Batch(Ok(vec![created("asset", seen)])))
        .unwrap();
    fixture.settler.signal().raise();
    fixture
        .wakes
        .recv_timeout(PATIENCE)
        .expect("no wake for the settled event");
    assert!(Instant::now() >= seen + QUIET);
    assert_eq!(fixture.pending.lock().unwrap().drain(Instant::now()).len(), 1);
}

#[test]
fn activity_that_arrives_unsignalled_puts_the_wake_off() {
    let fixture = fixture();
    // The event is stamped a second ahead, so the activity is in the channel
    // well before its quiet period ends, also on a machine that holds this
    // thread up between the raise and the send.
    let seen = Instant::now() + Duration::from_secs(1);
    fixture
        .sender
        .send(Message::Batch(Ok(vec![created("asset", seen)])))
        .unwrap();
    fixture.settler.signal().raise();
    let again = seen + Duration::from_millis(100);
    fixture
        .sender
        .send(Message::Activity(vec!["asset".into()], again))
        .unwrap();
    fixture
        .wakes
        .recv_timeout(PATIENCE)
        .expect("no wake for the settled event");
    assert!(Instant::now() >= again + QUIET);
}

#[test]
fn a_failure_wakes_the_waker_without_a_quiet_period() {
    let fixture = fixture();
    fixture
        .sender
        .send(Message::Batch(Err(vec![super::super::notify::Error::generic(
            "lost events",
        )])))
        .unwrap();
    fixture.settler.signal().raise();
    fixture.wakes.recv_timeout(PATIENCE).expect("no wake for the failure");
    let batches = fixture.pending.lock().unwrap().drain(Instant::now());
    assert!(batches[0].is_err());
}

#[test]
fn a_raise_with_nothing_to_hand_over_wakes_no_one() {
    let fixture = fixture();
    fixture.settler.signal().raise();
    assert_eq!(
        fixture.wakes.recv_timeout(Duration::from_millis(200)),
        Err(mpsc::RecvTimeoutError::Timeout)
    );
}

#[test]
fn dropping_the_settler_ends_its_thread() {
    let fixture = fixture();
    assert_eq!(Arc::strong_count(&fixture.pending), 2);
    drop(fixture.settler);
    assert_eq!(Arc::strong_count(&fixture.pending), 1);
}
