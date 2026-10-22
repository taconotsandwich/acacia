use super::*;

#[test]
fn notifications_assign_monotonic_ids_and_record_kind_and_text() {
    let mut queue = NotificationQueue::default();
    let first = queue.push(NotificationKind::Info, "World saved".into());
    let second = queue.push(NotificationKind::Error, "Save failed: disk full".into());
    let third = queue.push(
        NotificationKind::Warn,
        "No usable script-field descriptors".into(),
    );
    assert_eq!([first, second, third], [0, 1, 2]);
    let entries = queue.entries();
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0].id, first);
    assert_eq!(entries[0].text, "World saved");
    assert_eq!(entries[0].kind, NotificationKind::Info);
    assert_eq!(entries[1].id, second);
    assert_eq!(entries[1].text, "Save failed: disk full");
    assert_eq!(entries[1].kind, NotificationKind::Error);
    assert_eq!(entries[2].id, third);
    assert_eq!(entries[2].text, "No usable script-field descriptors");
    assert_eq!(entries[2].kind, NotificationKind::Warn);
}

#[test]
fn dismissal_preserves_siblings_and_tolerates_a_missing_id() {
    let mut queue = NotificationQueue::default();
    let first = queue.push(NotificationKind::Info, "First".into());
    let second = queue.push(NotificationKind::Info, "Second".into());
    queue.dismiss(first);
    assert_eq!(queue.entries().len(), 1);
    assert_eq!(queue.entries()[0].id, second);
    queue.dismiss(first);
    assert_eq!(queue.entries().len(), 1);
    assert_eq!(queue.entries()[0].id, second);
}

#[test]
fn delayed_dismissal_after_clear_cannot_remove_a_new_notification() {
    let mut queue = NotificationQueue::default();
    let old = queue.push(NotificationKind::Info, "Saved".into());
    queue.clear();
    let current = queue.push(NotificationKind::Error, "Disk full".into());
    queue.dismiss(old);
    assert_ne!(old, current);
    assert_eq!(queue.entries().len(), 1);
    assert_eq!(queue.entries()[0].text, "Disk full");
    assert_eq!(queue.entries()[0].kind, NotificationKind::Error);
    queue.dismiss(current);
    queue.dismiss(current);
    assert!(queue.entries().is_empty());
}
