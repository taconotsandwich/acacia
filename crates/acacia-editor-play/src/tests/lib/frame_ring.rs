use std::io::{Seek, SeekFrom, Write};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::frame_ring::{FrameRing, FrameRingError, FRAME_RING_SLOTS};

const PRODUCER: u8 = 1;
const CONSUMER: u8 = 2;

fn ring_path(dir: &tempfile::TempDir, name: &str) -> std::path::PathBuf {
    dir.path().join(name)
}

fn publish(ring: &FrameRing, fill: u8) -> u64 {
    let mut write = ring.begin_write().expect("a slot to write");
    write.bytes_mut().fill(fill);
    write.commit()
}

#[test]
fn consumer_takes_the_newest_ready_frame_it_has_not_shown() {
    let dir = tempfile::tempdir().unwrap();
    let path = ring_path(&dir, "ring");
    let editor = FrameRing::create(&path, 1, 8, 4).unwrap();
    let child = FrameRing::open(&path, 1).unwrap();

    assert!(editor.begin_read(0).is_none(), "an empty ring has no frame");
    assert_eq!(publish(&child, 1), 1);
    assert_eq!(publish(&child, 2), 2);

    let read = editor.begin_read(0).expect("the newest frame");
    assert_eq!(read.sequence(), 2);
    assert!(read.bytes().iter().all(|byte| *byte == 2));
    drop(read);
    assert!(editor.begin_read(2).is_none(), "frame 2 was already shown");
}

#[test]
fn producer_and_consumer_never_hold_the_same_slot() {
    let dir = tempfile::tempdir().unwrap();
    let path = ring_path(&dir, "ring");
    let editor = FrameRing::create(&path, 1, 8, 4).unwrap();
    let child = FrameRing::open(&path, 1).unwrap();

    publish(&child, 1);
    let read = editor.begin_read(0).unwrap();
    for frame in 2..20u8 {
        let mut write = child.begin_write().expect("a slot beside the read");
        assert_ne!(
            write.slot(),
            read.slot(),
            "frame {frame} reused the slot being read"
        );
        write.bytes_mut().fill(frame);
        write.commit();
    }
    assert!(
        read.bytes().iter().all(|byte| *byte == 1),
        "the held frame changed"
    );
    drop(read);

    let newest = editor.begin_read(1).unwrap();
    assert_eq!(newest.sequence(), 19);
    assert!(newest.bytes().iter().all(|byte| *byte == 19));
    let write = child.begin_write().unwrap();
    assert_ne!(write.slot(), newest.slot());
}

#[test]
fn producer_reuses_the_oldest_ready_slot_and_keeps_the_newest() {
    let dir = tempfile::tempdir().unwrap();
    let path = ring_path(&dir, "ring");
    let editor = FrameRing::create(&path, 1, 8, 4).unwrap();
    let child = FrameRing::open(&path, 1).unwrap();

    let mut slots = Vec::new();
    for frame in 1..=FRAME_RING_SLOTS as u8 {
        let mut write = child.begin_write().unwrap();
        slots.push(write.slot());
        write.bytes_mut().fill(frame);
        write.commit();
    }
    let write = child.begin_write().expect("the oldest Ready slot");
    assert_eq!(write.slot(), slots[0], "the producer reuses frame 1's slot");

    let read = editor.begin_read(0).unwrap();
    assert_eq!((read.sequence(), read.slot()), (3, slots[2]));
    assert!(read.bytes().iter().all(|byte| *byte == 3));
}

#[test]
fn full_ring_skips_the_frame() {
    let dir = tempfile::tempdir().unwrap();
    let path = ring_path(&dir, "ring");
    let editor = FrameRing::create(&path, 1, 8, 4).unwrap();
    let child = FrameRing::open(&path, 1).unwrap();

    publish(&child, 1);
    let first = editor.begin_read(0).unwrap();
    publish(&child, 2);
    let second = editor.begin_read(first.sequence()).unwrap();
    publish(&child, 3);

    assert!(
        child.begin_write().is_none(),
        "two slots are read and the third holds the newest frame"
    );
    drop(first);
    let write = child.begin_write().expect("the freed slot");
    assert_ne!(write.slot(), second.slot());
}

#[test]
fn concurrent_producer_and_consumer_never_share_a_slot_or_tear_a_frame() {
    const FRAMES: u64 = 20_000;
    let deadline = Instant::now() + Duration::from_secs(30);
    let dir = tempfile::tempdir().unwrap();
    let path = ring_path(&dir, "ring");
    let editor = FrameRing::create(&path, 1, 64, 32).unwrap();
    let holders: Arc<[AtomicU8; FRAME_RING_SLOTS]> =
        Arc::new(std::array::from_fn(|_| AtomicU8::new(0)));

    let producer = {
        let path = path.clone();
        let holders = Arc::clone(&holders);
        std::thread::spawn(move || {
            let child = FrameRing::open(&path, 1).unwrap();
            let mut skipped = 0u64;
            while child.newest_sequence() < FRAMES {
                assert!(Instant::now() < deadline, "the producer stalled");
                let Some(mut write) = child.begin_write() else {
                    skipped += 1;
                    std::thread::yield_now();
                    continue;
                };
                let slot = write.slot();
                let held = holders[slot].swap(PRODUCER, Ordering::SeqCst);
                assert_eq!(held, 0, "slot {slot} was already held by {held}");
                let fill = (child.newest_sequence() + 1) as u8;
                write.bytes_mut().fill(fill);
                holders[slot].store(0, Ordering::SeqCst);
                write.commit();
            }
            skipped
        })
    };

    let mut shown = 0;
    while shown < FRAMES {
        assert!(
            Instant::now() < deadline,
            "the consumer stalled at frame {shown}"
        );
        let Some(read) = editor.begin_read(shown) else {
            std::thread::yield_now();
            continue;
        };
        let slot = read.slot();
        let held = holders[slot].swap(CONSUMER, Ordering::SeqCst);
        assert_eq!(held, 0, "slot {slot} was already held by {held}");
        assert!(read.sequence() > shown, "frames went backwards");
        let fill = read.sequence() as u8;
        assert!(
            read.bytes().iter().all(|byte| *byte == fill),
            "frame {} was torn",
            read.sequence()
        );
        shown = read.sequence();
        holders[slot].store(0, Ordering::SeqCst);
    }
    producer.join().expect("the producer thread");
}

#[test]
fn generation_switch_moves_the_producer_to_the_new_ring() {
    let dir = tempfile::tempdir().unwrap();
    let old_path = ring_path(&dir, "ring-1");
    let new_path = ring_path(&dir, "ring-2");
    let old = FrameRing::create(&old_path, 1, 8, 4).unwrap();
    let child_old = FrameRing::open(&old_path, 1).unwrap();
    publish(&child_old, 1);

    let new = FrameRing::create(&new_path, 2, 64, 32).unwrap();
    assert!(matches!(
        FrameRing::open(&new_path, 1),
        Err(FrameRingError::Generation {
            expected: 1,
            found: 2
        })
    ));
    let child_new = FrameRing::open(&new_path, 2).unwrap();
    assert_eq!(
        (
            child_new.generation(),
            child_new.width(),
            child_new.height()
        ),
        (2, 64, 32)
    );
    assert_eq!(child_new.row_stride(), 256);
    drop(child_old);

    assert_eq!(
        publish(&child_new, 7),
        1,
        "a new ring counts from its own start"
    );
    let read = new.begin_read(0).unwrap();
    assert_eq!(read.bytes().len(), 256 * 32);
    assert!(read.bytes().iter().all(|byte| *byte == 7));
    assert_eq!(
        old.begin_read(0).unwrap().sequence(),
        1,
        "the old ring stays readable"
    );

    drop(old);
    assert!(!old_path.exists(), "the editor removes the ring it dropped");
}

#[test]
fn mapping_with_a_wrong_magic_or_version_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let path = ring_path(&dir, "ring");
    let _editor = FrameRing::create(&path, 1, 8, 4).unwrap();

    let patch = |offset: u64, bytes: &[u8]| {
        let mut file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
        file.seek(SeekFrom::Start(offset)).unwrap();
        file.write_all(bytes).unwrap();
    };

    patch(8, &2u32.to_ne_bytes());
    assert!(matches!(
        FrameRing::open(&path, 1),
        Err(FrameRingError::Version { found: 2 })
    ));
    patch(8, &1u32.to_ne_bytes());
    FrameRing::open(&path, 1).expect("the restored header");

    patch(0, b"NOTARING");
    assert!(matches!(
        FrameRing::open(&path, 1),
        Err(FrameRingError::NotARing)
    ));

    let short = ring_path(&dir, "short");
    std::fs::write(&short, b"ACAFRING").unwrap();
    assert!(matches!(
        FrameRing::open(&short, 1),
        Err(FrameRingError::NotARing)
    ));
}

#[test]
fn ring_refuses_to_replace_an_existing_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = ring_path(&dir, "ring");
    std::fs::write(&path, b"keep").unwrap();

    assert!(matches!(
        FrameRing::create(&path, 1, 8, 4),
        Err(FrameRingError::Io(_))
    ));
    assert_eq!(std::fs::read(&path).unwrap(), b"keep");
}

#[cfg(unix)]
#[test]
fn only_the_user_who_made_a_ring_can_read_or_write_its_file() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let path = ring_path(&dir, "ring");
    let _editor = FrameRing::create(&path, 1, 8, 4).unwrap();

    let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600, "the ring file's mode is {mode:o}");
}

#[test]
fn an_unlinked_ring_leaves_no_file_and_both_sides_keep_their_mappings() {
    let dir = tempfile::tempdir().unwrap();
    let path = ring_path(&dir, "ring");
    let mut editor = FrameRing::create(&path, 1, 8, 4).unwrap();
    let child = FrameRing::open(&path, 1).unwrap();

    editor.unlink().unwrap();

    assert!(!path.exists(), "the ring file outlived the unlink");
    publish(&child, 7);
    let read = editor
        .begin_read(0)
        .expect("the frame the child wrote after the unlink");
    assert!(read.bytes().iter().all(|byte| *byte == 7));
    drop(read);
    std::fs::write(&path, b"another file").unwrap();
    drop(editor);
    assert_eq!(
        std::fs::read(&path).unwrap(),
        b"another file",
        "a ring removed its file twice"
    );
}

#[cfg(target_os = "linux")]
#[test]
fn rings_live_in_the_runtime_directory_the_session_names() {
    use crate::frame_ring::runtime_directory;

    assert_eq!(
        runtime_directory(Some("/run/user/1000".into())),
        Some(std::path::PathBuf::from("/run/user/1000"))
    );
    assert_eq!(
        runtime_directory(Some("relative/run".into())),
        None,
        "the spec has a relative runtime directory ignored"
    );
    assert_eq!(runtime_directory(Some("".into())), None);
    assert_eq!(runtime_directory(None), None);
}
