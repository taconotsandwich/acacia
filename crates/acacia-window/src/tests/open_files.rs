use std::path::PathBuf;

use super::PendingOpenFiles;

#[test]
fn pending_open_files_preserves_fifo_order_and_empties_on_drain() {
    let mut queue = PendingOpenFiles::default();
    assert!(queue.is_empty());
    assert_eq!(queue.len(), 0);

    queue.push(PathBuf::from("/tmp/alpha.acaprj"));
    queue.extend([PathBuf::from("/tmp/beta.acaprj"), PathBuf::from("/tmp/gamma.acaprj")]);
    assert!(!queue.is_empty());
    assert_eq!(queue.len(), 3);

    let drained = queue.drain();
    assert_eq!(
        drained,
        vec![
            PathBuf::from("/tmp/alpha.acaprj"),
            PathBuf::from("/tmp/beta.acaprj"),
            PathBuf::from("/tmp/gamma.acaprj"),
        ]
    );
    assert!(queue.is_empty());
    assert_eq!(queue.len(), 0);
    assert!(queue.drain().is_empty());
}
