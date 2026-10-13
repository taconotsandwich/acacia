use super::super::notify::Event;
use super::*;

#[test]
fn repeated_renames_keep_bounded_relations_until_the_paths_settle() {
    let (sender, receiver) = std::sync::mpsc::channel();
    let mut pending = PendingEvents::new(receiver, Duration::from_millis(400));
    let start = Instant::now();
    let mut rename = Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::Both)));
    rename.paths = vec!["a".into(), "b".into()];
    sender
        .send(Message::Batch(Ok(vec![DebouncedEvent::new(rename, start)])))
        .unwrap();
    for n in 1..=100 {
        let paths = if n % 2 == 0 {
            vec!["a".into(), "b".into()]
        } else {
            vec!["b".into(), "a".into()]
        };
        let now = start + Duration::from_millis(n * 100);
        sender.send(Message::Link(paths)).unwrap();
        sender
            .send(Message::Activity(vec!["b".into()], now))
            .unwrap();
        assert!(pending.drain(now).is_empty());
        assert_eq!(pending.links.len(), 1);
    }
    assert_eq!(
        pending.drain(start + Duration::from_millis(10_400)).len(),
        1
    );
    assert!(pending.links.is_empty());
}
