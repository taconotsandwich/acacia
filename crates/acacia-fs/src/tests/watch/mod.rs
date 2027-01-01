use super::*;
use notify::{
    Event, EventKind,
    event::{CreateKind, ModifyKind, RenameMode},
};

fn event(paths: &[&str], kind: EventKind, at: Instant) -> DebouncedEvent {
    let mut event = Event::new(kind);
    event.paths = paths.iter().map(std::path::PathBuf::from).collect();
    DebouncedEvent::new(event, at)
}

struct Told(mpsc::Sender<()>);

impl std::task::Wake for Told {
    fn wake(self: Arc<Self>) {
        let _ = self.0.send(());
    }
}

/// A waker, and the channel that receives one unit for each wake.
pub(super) fn told() -> (Waker, mpsc::Receiver<()>) {
    let (sender, wakes) = mpsc::channel();
    (Waker::from(Arc::new(Told(sender))), wakes)
}

fn queue() -> (mpsc::Sender<Message>, PendingEvents, Instant) {
    let (sender, receiver) = mpsc::channel();
    (
        sender,
        PendingEvents::new(receiver, Duration::from_millis(400)),
        Instant::now(),
    )
}

#[test]
fn create_waits_for_a_later_write_suppressed_by_the_debouncer() {
    let (sender, mut pending, start) = queue();
    sender.send(Message::Activity(vec!["asset".into()], start)).unwrap();
    sender
        .send(Message::Activity(
            vec!["asset".into()],
            start + Duration::from_millis(300),
        ))
        .unwrap();
    sender
        .send(Message::Batch(Ok(vec![event(
            &["asset"],
            EventKind::Create(CreateKind::File),
            start,
        )])))
        .unwrap();
    assert!(pending.drain(start + Duration::from_millis(400)).is_empty());
    assert!(pending.drain(start + Duration::from_millis(699)).is_empty());
    let batches = pending.drain(start + Duration::from_millis(700));
    assert_eq!(batches.len(), 1);
    assert_eq!(
        batches[0].as_ref().unwrap()[0].paths,
        [std::path::PathBuf::from("asset")]
    );
    assert!(pending.drain(start + Duration::from_secs(1)).is_empty());
}

#[test]
fn delayed_delivery_does_not_start_another_quiet_period() {
    let (sender, mut pending, start) = queue();
    sender
        .send(Message::Batch(Ok(vec![event(
            &["asset"],
            EventKind::Create(CreateKind::File),
            start,
        )])))
        .unwrap();
    assert_eq!(pending.drain(start + Duration::from_millis(500)).len(), 1);
}

#[test]
fn an_unrelated_busy_path_does_not_delay_a_quiet_path() {
    let (sender, mut pending, start) = queue();
    sender
        .send(Message::Batch(Ok(vec![
            event(&["quiet"], EventKind::Create(CreateKind::File), start),
            event(&["busy"], EventKind::Create(CreateKind::File), start),
        ])))
        .unwrap();
    sender
        .send(Message::Activity(
            vec!["busy".into()],
            start + Duration::from_millis(300),
        ))
        .unwrap();
    let batches = pending.drain(start + Duration::from_millis(400));
    let ready = batches[0].as_ref().unwrap();
    assert_eq!(ready.len(), 1);
    assert_eq!(ready[0].paths[0], Path::new("quiet"));
    assert_eq!(pending.drain(start + Duration::from_millis(700)).len(), 1);
}

#[test]
fn rename_preserves_both_paths_and_waits_for_destination_writes() {
    let (sender, mut pending, start) = queue();
    sender
        .send(Message::Batch(Ok(vec![event(
            &["before", "after"],
            EventKind::Modify(ModifyKind::Name(RenameMode::Both)),
            start,
        )])))
        .unwrap();
    sender
        .send(Message::Activity(
            vec!["after".into()],
            start + Duration::from_millis(300),
        ))
        .unwrap();
    assert!(pending.drain(start + Duration::from_millis(400)).is_empty());
    let batches = pending.drain(start + Duration::from_millis(700));
    assert_eq!(
        batches[0].as_ref().unwrap()[0].paths,
        [std::path::PathBuf::from("before"), std::path::PathBuf::from("after")]
    );
}

#[test]
fn errors_do_not_discard_changes_waiting_for_quiet() {
    let (sender, mut pending, start) = queue();
    sender
        .send(Message::Batch(Err(vec![notify::Error::generic("lost events")])))
        .unwrap();
    sender
        .send(Message::Batch(Ok(vec![event(
            &["asset"],
            EventKind::Create(CreateKind::File),
            start,
        )])))
        .unwrap();
    let batches = pending.drain(start);
    assert_eq!(batches.len(), 1);
    assert!(matches!(
        &batches[0].as_ref().unwrap_err()[0].kind,
        notify::ErrorKind::Generic(message) if message == "lost events"
    ));
    assert_eq!(pending.drain(start + Duration::from_millis(400)).len(), 1);
}

#[test]
fn pathless_rescan_requests_survive_delivery() {
    let (sender, mut pending, start) = queue();
    let mut rescan = event(&[], EventKind::Other, start);
    rescan.event.attrs.set_flag(notify::event::Flag::Rescan);
    sender.send(Message::Batch(Ok(vec![rescan]))).unwrap();
    let batches = pending.drain(start + Duration::from_millis(400));
    assert!(batches[0].as_ref().unwrap()[0].need_rescan());
}

#[test]
fn zero_quiet_period_is_rejected_before_starting_threads() {
    assert!(EventWatcher::new(Duration::ZERO).is_err());
}

#[test]
fn native_watcher_delivers_replacement_and_stops_on_drop() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().canonicalize().unwrap();
    let destination = root.join("asset.txt");
    std::fs::write(&destination, b"old").unwrap();
    let mut watcher = EventWatcher::new(Duration::from_millis(40)).unwrap();
    watcher.watch(&root, notify::RecursiveMode::Recursive).unwrap();
    let replacement = root.join("temporary");
    std::fs::write(&replacement, b"replacement").unwrap();
    std::fs::rename(&replacement, &destination).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let found = watcher
            .drain()
            .into_iter()
            .flat_map(|batch| batch.expect("native watcher failed"))
            .any(|event| event.paths.contains(&destination));
        if found {
            break;
        }
        assert!(Instant::now() < deadline, "replacement event did not arrive");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(std::fs::read(destination).unwrap(), b"replacement");
    drop(watcher);
}

#[test]
fn later_rename_destinations_gate_held_events_before_the_next_batch() {
    for use_identity in [false, true] {
        let (sender, mut pending, start) = queue();
        let rename = EventKind::Modify(ModifyKind::Name(RenameMode::Both));
        sender
            .send(Message::Batch(Ok(vec![event(&["a", "b"], rename, start)])))
            .unwrap();
        sender
            .send(Message::Activity(vec!["b".into()], start + Duration::from_millis(300)))
            .unwrap();
        assert!(pending.drain(start + Duration::from_millis(400)).is_empty());
        sender
            .send(Message::Activity(
                vec!["b".into(), "c".into()],
                start + Duration::from_millis(600),
            ))
            .unwrap();
        if use_identity {
            let id = notify_debouncer_full::file_id::FileId::new_inode(1, 2);
            sender.send(Message::Identity("b".into(), id)).unwrap();
            sender.send(Message::Identity("c".into(), id)).unwrap();
        } else {
            sender.send(Message::Link(vec!["b".into(), "c".into()])).unwrap();
        }
        sender
            .send(Message::Activity(vec!["c".into()], start + Duration::from_millis(900)))
            .unwrap();
        assert!(pending.drain(start + Duration::from_millis(1000)).is_empty());
        sender
            .send(Message::Batch(Ok(vec![event(
                &["b", "c"],
                rename,
                start + Duration::from_millis(600),
            )])))
            .unwrap();
        assert!(pending.drain(start + Duration::from_millis(1299)).is_empty());
        let batches = pending.drain(start + Duration::from_millis(1300));
        let events = batches[0].as_ref().unwrap();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].paths[0], Path::new("a"));
        assert_eq!(events[1].paths[0], Path::new("b"));

        sender
            .send(Message::Activity(vec!["a".into()], start + Duration::from_millis(1400)))
            .unwrap();
        sender
            .send(Message::Activity(vec!["c".into()], start + Duration::from_millis(1700)))
            .unwrap();
        sender
            .send(Message::Batch(Ok(vec![event(
                &["a"],
                EventKind::Create(CreateKind::File),
                start + Duration::from_millis(1400),
            )])))
            .unwrap();
        assert_eq!(
            pending.drain(start + Duration::from_millis(1800)).len(),
            1,
            "settled rename links must retire before a path is reused"
        );
    }
}

#[test]
fn a_new_source_path_does_not_overtake_its_held_rename() {
    let (sender, mut pending, start) = queue();
    let rename = EventKind::Modify(ModifyKind::Name(RenameMode::Both));
    sender
        .send(Message::Batch(Ok(vec![event(&["a", "b"], rename, start)])))
        .unwrap();
    sender
        .send(Message::Activity(vec!["b".into()], start + Duration::from_millis(600)))
        .unwrap();
    sender
        .send(Message::Batch(Ok(vec![event(
            &["a"],
            EventKind::Create(CreateKind::File),
            start + Duration::from_millis(350),
        )])))
        .unwrap();
    assert!(pending.drain(start + Duration::from_millis(800)).is_empty());
    let batches = pending.drain(start + Duration::from_millis(1000));
    let events = batches[0].as_ref().unwrap();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].kind, rename);
    assert!(matches!(events[1].kind, EventKind::Create(_)));
}

#[test]
fn a_child_event_cannot_overtake_its_held_directory_event() {
    let (sender, mut pending, start) = queue();
    let removed = EventKind::Remove(notify::event::RemoveKind::Folder);
    sender
        .send(Message::Batch(Ok(vec![
            event(&["folder"], removed, start),
            event(&["folder/first"], EventKind::Create(CreateKind::File), start),
            event(&["independent"], EventKind::Create(CreateKind::File), start),
        ])))
        .unwrap();
    sender
        .send(Message::Activity(
            vec!["folder/second".into()],
            start + Duration::from_millis(300),
        ))
        .unwrap();
    let first = pending.drain(start + Duration::from_millis(400));
    let first = first[0].as_ref().unwrap();
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].paths[0], Path::new("independent"));
    let later = pending.drain(start + Duration::from_millis(700));
    let later = later[0].as_ref().unwrap();
    assert_eq!(later.len(), 2);
    assert_eq!(later[0].kind, removed);
    assert_eq!(later[1].paths[0], Path::new("folder/first"));
}

#[test]
fn structural_ancestor_activity_gates_children_before_batch_delivery() {
    let (sender, mut pending, start) = queue();
    sender
        .send(Message::Batch(Ok(vec![event(
            &["folder/asset"],
            EventKind::Create(CreateKind::File),
            start,
        )])))
        .unwrap();
    sender
        .send(Message::Activity(
            vec!["folder/asset".into()],
            start + Duration::from_millis(300),
        ))
        .unwrap();
    assert!(pending.drain(start + Duration::from_millis(400)).is_empty());
    sender
        .send(Message::Structural(
            vec!["folder".into()],
            start + Duration::from_millis(600),
        ))
        .unwrap();
    assert!(pending.drain(start + Duration::from_millis(700)).is_empty());
    assert_eq!(pending.drain(start + Duration::from_millis(1000)).len(), 1);
}

#[test]
fn parent_metadata_activity_does_not_block_a_quiet_child() {
    let (sender, mut pending, start) = queue();
    sender
        .send(Message::Batch(Ok(vec![event(
            &["folder/asset"],
            EventKind::Create(CreateKind::File),
            start,
        )])))
        .unwrap();
    sender
        .send(Message::Activity(
            vec!["folder".into()],
            start + Duration::from_millis(300),
        ))
        .unwrap();
    assert_eq!(pending.drain(start + Duration::from_millis(400)).len(), 1);
}

#[test]
fn settle_reports_when_the_first_held_event_can_leave() {
    let (sender, mut pending, start) = queue();
    assert_eq!(pending.settle(start), None);
    sender
        .send(Message::Batch(Ok(vec![
            event(&["late"], EventKind::Create(CreateKind::File), start),
            event(&["early"], EventKind::Create(CreateKind::File), start),
        ])))
        .unwrap();
    sender
        .send(Message::Activity(
            vec!["late".into()],
            start + Duration::from_millis(300),
        ))
        .unwrap();
    sender
        .send(Message::Activity(
            vec!["early".into()],
            start + Duration::from_millis(100),
        ))
        .unwrap();
    assert_eq!(
        pending.settle(start + Duration::from_millis(400)),
        Some(start + Duration::from_millis(500))
    );
    assert_eq!(
        pending.settle(start + Duration::from_millis(500)),
        Some(start + Duration::from_millis(700))
    );
    assert_eq!(pending.settle(start + Duration::from_millis(700)), None);
    let batches = pending.drain(start + Duration::from_millis(700));
    let events = batches[0].as_ref().unwrap();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].paths[0], Path::new("early"));
    assert_eq!(events[1].paths[0], Path::new("late"));
}

#[test]
fn an_event_held_behind_an_earlier_one_adds_no_time_of_its_own() {
    let (sender, mut pending, start) = queue();
    sender
        .send(Message::Batch(Ok(vec![
            event(&["folder"], EventKind::Remove(notify::event::RemoveKind::Folder), start),
            event(&["folder/first"], EventKind::Create(CreateKind::File), start),
        ])))
        .unwrap();
    sender
        .send(Message::Activity(
            vec!["folder/second".into()],
            start + Duration::from_millis(300),
        ))
        .unwrap();
    assert_eq!(
        pending.settle(start + Duration::from_millis(400)),
        Some(start + Duration::from_millis(700))
    );
    assert!(pending.drain(start + Duration::from_millis(699)).is_empty());
    let batches = pending.drain(start + Duration::from_millis(700));
    assert_eq!(batches[0].as_ref().unwrap().len(), 2);
}

#[test]
fn a_waker_is_told_once_of_what_a_drain_hands_over() {
    let (sender, mut pending, start) = queue();
    let (waker, wakes) = told();
    pending.set_waker(waker);
    assert!(pending.announce().is_none(), "nothing waits");
    sender
        .send(Message::Batch(Ok(vec![event(
            &["asset"],
            EventKind::Create(CreateKind::File),
            start,
        )])))
        .unwrap();
    pending.settle(start + Duration::from_millis(399));
    assert!(pending.announce().is_none(), "a held event is not handed over");
    pending.settle(start + Duration::from_millis(400));
    pending.announce().expect("a settled event waits").wake();
    assert_eq!(wakes.try_iter().count(), 1);
    assert!(pending.announce().is_none(), "told once");

    sender
        .send(Message::Batch(Ok(vec![event(
            &["other"],
            EventKind::Create(CreateKind::File),
            start,
        )])))
        .unwrap();
    pending.settle(start + Duration::from_millis(400));
    assert!(
        pending.announce().is_none(),
        "one telling covers what settles before the drain"
    );
    assert_eq!(pending.drain(start + Duration::from_millis(400)).len(), 1);
    assert!(pending.announce().is_none(), "a drain leaves nothing to tell");

    sender
        .send(Message::Batch(Ok(vec![event(
            &["third"],
            EventKind::Create(CreateKind::File),
            start,
        )])))
        .unwrap();
    pending.settle(start + Duration::from_millis(400));
    assert!(pending.announce().is_some(), "what settles after a drain is told again");
}

#[test]
fn a_waker_is_told_of_a_failure() {
    let (sender, mut pending, start) = queue();
    let (waker, _wakes) = told();
    pending.set_waker(waker);
    sender
        .send(Message::Batch(Err(vec![notify::Error::generic("lost events")])))
        .unwrap();
    pending.settle(start);
    assert!(pending.announce().is_some());
    assert!(pending.announce().is_none());
}

#[test]
fn a_waker_set_while_a_batch_waits_is_told_of_it() {
    let (sender, mut pending, start) = queue();
    sender
        .send(Message::Batch(Ok(vec![event(
            &["asset"],
            EventKind::Create(CreateKind::File),
            start,
        )])))
        .unwrap();
    pending.settle(start + Duration::from_millis(400));
    assert!(pending.announce().is_none(), "no waker to tell");

    let (first, first_wakes) = told();
    pending.set_waker(first);
    pending.announce().expect("the waiting batch is told").wake();
    assert_eq!(first_wakes.try_iter().count(), 1);

    let (second, second_wakes) = told();
    pending.set_waker(second);
    pending.announce().expect("the waker set later is told too").wake();
    assert_eq!(second_wakes.try_iter().count(), 1);
    assert_eq!(first_wakes.try_iter().count(), 0);
}

fn drain_on_each_wake_until(watcher: &EventWatcher, wakes: &mpsc::Receiver<()>, path: &Path) {
    loop {
        wakes
            .recv_timeout(Duration::from_secs(5))
            .expect("no wake for a settled batch");
        let batches = watcher.drain();
        assert!(!batches.is_empty(), "a wake with nothing to drain");
        let found = batches
            .into_iter()
            .flat_map(|batch| batch.expect("native watcher failed"))
            .any(|event| event.paths.iter().any(|changed| changed == path));
        if found {
            return;
        }
    }
}

#[test]
fn a_waker_is_woken_for_a_settled_batch_nobody_drained() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().canonicalize().unwrap();
    let mut watcher = EventWatcher::new(Duration::from_millis(40)).unwrap();
    watcher.watch(&root, notify::RecursiveMode::Recursive).unwrap();
    let (waker, wakes) = told();
    watcher.set_waker(waker);
    let asset = root.join("asset.txt");
    std::fs::write(&asset, b"content").unwrap();
    drain_on_each_wake_until(&watcher, &wakes, &asset);
    let later = root.join("later.txt");
    std::fs::write(&later, b"content").unwrap();
    drain_on_each_wake_until(&watcher, &wakes, &later);
}

#[test]
fn a_waker_set_on_a_watcher_with_a_waiting_batch_is_woken_for_it() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().canonicalize().unwrap();
    let mut watcher = EventWatcher::new(Duration::from_millis(40)).unwrap();
    watcher.watch(&root, notify::RecursiveMode::Recursive).unwrap();
    let (first, first_wakes) = told();
    watcher.set_waker(first);
    std::fs::write(root.join("asset.txt"), b"content").unwrap();
    first_wakes
        .recv_timeout(Duration::from_secs(5))
        .expect("no wake for the settled batch");
    let (second, second_wakes) = told();
    watcher.set_waker(second);
    second_wakes
        .recv_timeout(Duration::from_secs(5))
        .expect("no wake for the batch that waited when the waker was set");
    assert!(!watcher.drain().is_empty());
}

#[test]
fn reading_watched_files_hands_nothing_over() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().canonicalize().unwrap();
    let read = root.join("read.txt");
    std::fs::write(&read, b"content").unwrap();
    let mut watcher = EventWatcher::new(Duration::from_millis(40)).unwrap();
    watcher.watch(&root, notify::RecursiveMode::Recursive).unwrap();
    let (waker, wakes) = told();
    watcher.set_waker(waker);

    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
    assert_eq!(std::fs::read(&read).unwrap(), b"content");
    let written = root.join("written.txt");
    std::fs::write(&written, b"content").unwrap();

    let mut found = false;
    while !found {
        wakes
            .recv_timeout(Duration::from_secs(5))
            .expect("no wake for the written file");
        for event in watcher
            .drain()
            .into_iter()
            .flat_map(|batch| batch.expect("native watcher failed"))
        {
            assert!(!matches!(event.kind, EventKind::Access(_)), "{event:?}");
            found |= event.paths.contains(&written);
        }
    }
}
