use std::io::{Seek, SeekFrom, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

use crate::FrameDescriptor;
use crate::frame_ring::{FRAME_RING_SLOTS, FrameRing, FrameRingError, FrameStorage, VERSION};

const PRODUCER: u8 = 1;
const CONSUMER: u8 = 2;

fn descriptor(generation: u64, width: u32, height: u32) -> FrameDescriptor {
    FrameDescriptor::new(generation, width, height).unwrap()
}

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
    let editor = FrameRing::create(&path, descriptor(1, 8, 4), FrameStorage::Memory).unwrap();
    let child = FrameRing::open(&path, descriptor(1, 8, 4)).unwrap();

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
    let editor = FrameRing::create(&path, descriptor(1, 8, 4), FrameStorage::Memory).unwrap();
    let child = FrameRing::open(&path, descriptor(1, 8, 4)).unwrap();

    publish(&child, 1);
    let read = editor.begin_read(0).unwrap();
    for frame in 2..20u8 {
        let mut write = child.begin_write().expect("a slot beside the read");
        assert_ne!(write.slot(), read.slot(), "frame {frame} reused the slot being read");
        write.bytes_mut().fill(frame);
        write.commit();
    }
    assert!(read.bytes().iter().all(|byte| *byte == 1), "the held frame changed");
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
    let editor = FrameRing::create(&path, descriptor(1, 8, 4), FrameStorage::Memory).unwrap();
    let child = FrameRing::open(&path, descriptor(1, 8, 4)).unwrap();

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
    let editor = FrameRing::create(&path, descriptor(1, 8, 4), FrameStorage::Memory).unwrap();
    let child = FrameRing::open(&path, descriptor(1, 8, 4)).unwrap();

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
    let editor = FrameRing::create(&path, descriptor(1, 64, 32), FrameStorage::Memory).unwrap();
    let holders: Arc<[AtomicU8; FRAME_RING_SLOTS]> = Arc::new(std::array::from_fn(|_| AtomicU8::new(0)));

    let producer = {
        let path = path.clone();
        let descriptor = editor.descriptor();
        let holders = Arc::clone(&holders);
        std::thread::spawn(move || {
            let child = FrameRing::open(&path, descriptor).unwrap();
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
        assert!(Instant::now() < deadline, "the consumer stalled at frame {shown}");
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
    let old = FrameRing::create(&old_path, descriptor(1, 8, 4), FrameStorage::Memory).unwrap();
    let child_old = FrameRing::open(&old_path, descriptor(1, 8, 4)).unwrap();
    publish(&child_old, 1);

    let new = FrameRing::create(&new_path, descriptor(2, 64, 32), FrameStorage::Memory).unwrap();
    assert!(matches!(
        FrameRing::open(&new_path, descriptor(1, 64, 32)),
        Err(FrameRingError::Generation { expected: 1, found: 2 })
    ));
    let child_new = FrameRing::open(&new_path, descriptor(2, 64, 32)).unwrap();
    assert_eq!(
        (child_new.generation(), child_new.width(), child_new.height()),
        (2, 64, 32)
    );
    assert_eq!(child_new.row_stride(), 256);
    drop(child_old);

    assert_eq!(publish(&child_new, 7), 1, "a new ring counts from its own start");
    let read = new.begin_read(0).unwrap();
    assert_eq!(read.bytes().len(), 256 * 32);
    assert!(read.bytes().iter().all(|byte| *byte == 7));
    assert_eq!(old.begin_read(0).unwrap().sequence(), 1, "the old ring stays readable");

    drop(old);
    assert!(!old_path.exists(), "the editor removes the ring it dropped");
}

#[test]
fn mapping_with_a_wrong_magic_or_version_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let path = ring_path(&dir, "ring");
    let _editor = FrameRing::create(&path, descriptor(1, 8, 4), FrameStorage::Memory).unwrap();

    let patch = |offset: u64, bytes: &[u8]| {
        let mut file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
        file.seek(SeekFrom::Start(offset)).unwrap();
        file.write_all(bytes).unwrap();
    };

    let unsupported = VERSION + 1;
    patch(8, &unsupported.to_ne_bytes());
    let Err(error) = FrameRing::open(&path, descriptor(1, 8, 4)) else {
        panic!("an unsupported frame ring version must fail");
    };
    assert!(matches!(error, FrameRingError::Version { found } if found == unsupported));
    assert_eq!(
        error.to_string(),
        format!("frame ring: unsupported version {unsupported}; expected {VERSION}")
    );
    patch(8, &VERSION.to_ne_bytes());
    FrameRing::open(&path, descriptor(1, 8, 4)).expect("the restored header");

    patch(0, b"NOTARING");
    assert!(matches!(
        FrameRing::open(&path, descriptor(1, 8, 4)),
        Err(FrameRingError::NotARing)
    ));

    let short = ring_path(&dir, "short");
    std::fs::write(&short, b"ACAFRING").unwrap();
    assert!(matches!(
        FrameRing::open(&short, descriptor(1, 8, 4)),
        Err(FrameRingError::NotARing)
    ));
}

#[test]
fn ring_refuses_to_replace_an_existing_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = ring_path(&dir, "ring");
    std::fs::write(&path, b"keep").unwrap();

    assert!(matches!(
        FrameRing::create(&path, descriptor(1, 8, 4), FrameStorage::Memory),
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
    let _editor = FrameRing::create(&path, descriptor(1, 8, 4), FrameStorage::Memory).unwrap();

    let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600, "the ring file's mode is {mode:o}");
}

#[test]
fn an_unlinked_ring_leaves_no_file_and_both_sides_keep_their_mappings() {
    let dir = tempfile::tempdir().unwrap();
    let path = ring_path(&dir, "ring");
    let mut editor = FrameRing::create(&path, descriptor(1, 8, 4), FrameStorage::Memory).unwrap();
    let child = FrameRing::open(&path, descriptor(1, 8, 4)).unwrap();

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

#[test]
fn rings_live_in_the_private_runtime_directory() {
    assert_eq!(
        crate::frame_ring::ring_directory().unwrap(),
        acacia_paths::runtime::runtime_dir()
    );
}

fn gpu_rings(dir: &tempfile::TempDir) -> (FrameRing, FrameRing) {
    let path = ring_path(dir, "gpu-ring");
    let editor = FrameRing::create(&path, descriptor(1, 8, 4), FrameStorage::Gpu).unwrap();
    let child = FrameRing::open(&path, descriptor(1, 8, 4)).unwrap();
    (editor, child)
}

#[test]
fn a_gpu_ring_file_holds_only_its_header() {
    let dir = tempfile::tempdir().unwrap();
    let path = ring_path(&dir, "ring");
    let editor = FrameRing::create(&path, descriptor(1, 1920, 1080), FrameStorage::Gpu).unwrap();
    assert_eq!(std::fs::metadata(&path).unwrap().len(), 4096);
    let child = FrameRing::open(&path, editor.descriptor()).unwrap();
    assert_eq!(
        (editor.storage(), child.storage()),
        (FrameStorage::Gpu, FrameStorage::Gpu)
    );

    let mut write = child.begin_write().unwrap();
    assert!(write.bytes_mut().is_empty(), "a GPU slot has no file bytes");
    write.commit();
    assert!(editor.begin_read(0).unwrap().bytes().is_empty());
}

#[test]
fn a_ring_of_unknown_storage_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let path = ring_path(&dir, "ring");
    let _editor = FrameRing::create(&path, descriptor(1, 8, 4), FrameStorage::Memory).unwrap();
    let patch = |bytes: &[u8]| {
        let mut file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
        file.seek(SeekFrom::Start(44)).unwrap();
        file.write_all(bytes).unwrap();
    };

    patch(&9u32.to_ne_bytes());
    assert!(matches!(
        FrameRing::open(&path, descriptor(1, 8, 4)),
        Err(FrameRingError::Storage { found: 9 })
    ));
    patch(&1u32.to_ne_bytes());
    let child = FrameRing::open(&path, descriptor(1, 8, 4)).expect("the restored header");
    assert_eq!(child.storage(), FrameStorage::Memory);
}

/// The child claims a slot before its GPU draws into it and commits it only
/// once that work completed, so the editor never samples a slot mid-draw.
#[test]
fn a_gpu_slot_still_being_drawn_is_not_ready() {
    let dir = tempfile::tempdir().unwrap();
    let (editor, child) = gpu_rings(&dir);

    let slot = child.claim_write().unwrap();
    assert_eq!(editor.claim_read(0), None, "the slot is still drawn");
    assert_eq!(child.commit_slot(slot), 1);
    assert_eq!(editor.claim_read(0), Some((slot, 1)));
}

/// The editor keeps the frame it shows and the one it just took until its
/// sampling of each has finished; the child draws into the third slot only.
#[test]
fn a_gpu_slot_the_editor_still_samples_is_never_drawn_into() {
    let dir = tempfile::tempdir().unwrap();
    let (editor, child) = gpu_rings(&dir);

    let first = child.claim_write().unwrap();
    child.commit_slot(first);
    let (shown, _) = editor.claim_read(0).unwrap();
    let second = child.claim_write().unwrap();
    assert_ne!(second, shown);
    child.commit_slot(second);
    let (sampling, sequence) = editor.claim_read(1).unwrap();
    assert_eq!((sampling, sequence), (second, 2));

    let third = child.claim_write().expect("the slot the editor does not hold");
    assert!(third != shown && third != sampling);
    child.commit_slot(third);
    assert_eq!(
        child.claim_write(),
        None,
        "the editor samples two slots and the third holds the newest frame"
    );

    editor.release_slot(shown);
    assert_eq!(child.claim_write(), Some(shown));
}

#[test]
fn an_abandoned_gpu_slot_is_free_again_and_shows_no_frame() {
    let dir = tempfile::tempdir().unwrap();
    let (editor, child) = gpu_rings(&dir);

    let slot = child.claim_write().unwrap();
    child.abandon_slot(slot);

    assert_eq!(editor.claim_read(0), None);
    assert_eq!(child.newest_sequence(), 0);
    let mut claimed: Vec<usize> = (0..FRAME_RING_SLOTS)
        .map(|_| child.claim_write().expect("every slot is free"))
        .collect();
    claimed.sort_unstable();
    assert_eq!(claimed, [0, 1, 2]);
}

/// A render thread claims slots, a publisher thread commits each one later
/// as its GPU work completes, and the editor frees a slot only when it takes
/// the next frame, as its sampling of the previous one finishes.
#[test]
fn gpu_slots_committed_and_freed_late_are_never_shared() {
    const FRAMES: u64 = 5_000;
    let deadline = Instant::now() + Duration::from_secs(30);
    let dir = tempfile::tempdir().unwrap();
    let path = ring_path(&dir, "ring");
    let editor = FrameRing::create(&path, descriptor(1, 8, 4), FrameStorage::Gpu).unwrap();
    let child = Arc::new(FrameRing::open(&path, descriptor(1, 8, 4)).unwrap());
    let holders: Arc<[AtomicU8; FRAME_RING_SLOTS]> = Arc::new(std::array::from_fn(|_| AtomicU8::new(0)));
    let (drawn, completed) = std::sync::mpsc::channel::<usize>();

    let publisher = {
        let child = Arc::clone(&child);
        let holders = Arc::clone(&holders);
        std::thread::spawn(move || {
            for slot in completed {
                holders[slot].store(0, Ordering::SeqCst);
                child.commit_slot(slot);
            }
        })
    };
    let renderer = {
        let child = Arc::clone(&child);
        let holders = Arc::clone(&holders);
        std::thread::spawn(move || {
            let mut claimed = 0;
            while claimed < FRAMES {
                assert!(Instant::now() < deadline, "the renderer stalled");
                let Some(slot) = child.claim_write() else {
                    std::thread::yield_now();
                    continue;
                };
                let held = holders[slot].swap(PRODUCER, Ordering::SeqCst);
                assert_eq!(held, 0, "slot {slot} was already held by {held}");
                drawn.send(slot).unwrap();
                claimed += 1;
            }
        })
    };

    let mut shown = 0;
    let mut sampled: Option<usize> = None;
    while shown < FRAMES {
        assert!(Instant::now() < deadline, "the editor stalled at frame {shown}");
        let Some((slot, sequence)) = editor.claim_read(shown) else {
            std::thread::yield_now();
            continue;
        };
        let held = holders[slot].swap(CONSUMER, Ordering::SeqCst);
        assert_eq!(held, 0, "slot {slot} was already held by {held}");
        assert!(sequence > shown, "frames went backwards");
        shown = sequence;
        if let Some(previous) = sampled.replace(slot) {
            holders[previous].store(0, Ordering::SeqCst);
            editor.release_slot(previous);
        }
    }
    renderer.join().expect("the renderer thread");
    publisher.join().expect("the publisher thread");
}

#[test]
fn a_resize_moves_gpu_frames_to_a_ring_of_the_next_generation() {
    let dir = tempfile::tempdir().unwrap();
    let (old, child_old) = gpu_rings(&dir);
    let slot = child_old.claim_write().unwrap();
    child_old.commit_slot(slot);
    let (held, _) = old.claim_read(0).unwrap();

    let new_path = ring_path(&dir, "gpu-ring-2");
    let new = FrameRing::create(&new_path, descriptor(2, 64, 32), FrameStorage::Gpu).unwrap();
    assert!(matches!(
        FrameRing::open(&new_path, descriptor(1, 64, 32)),
        Err(FrameRingError::Generation { expected: 1, found: 2 })
    ));
    let child_new = FrameRing::open(&new_path, descriptor(2, 64, 32)).unwrap();
    assert_eq!(
        (
            child_new.generation(),
            child_new.width(),
            child_new.height(),
            child_new.storage()
        ),
        (2, 64, 32, FrameStorage::Gpu)
    );
    drop(child_old);

    let first = child_new.claim_write().unwrap();
    assert_eq!(child_new.commit_slot(first), 1, "a new ring counts from its own start");
    assert_eq!(new.claim_read(0), Some((first, 1)));
    old.release_slot(held);
    assert_eq!(old.newest_sequence(), 1, "the old ring stays readable");
}
#[cfg(not(any(target_os = "linux", target_os = "macos")))]
#[test]
fn unsupported_frame_handle_platforms_do_not_offer_a_channel() {
    use crate::frame_handles::{FRAME_HANDLES_ENV, FrameHandleReceiver, FrameHandleSender};

    let mut command = std::process::Command::new(std::env::current_exe().unwrap());
    let error = FrameHandleSender::for_child(&mut command).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::Unsupported);
    assert!(command.get_envs().all(|(name, _)| name != FRAME_HANDLES_ENV));
    assert!(FrameHandleReceiver::from_env().unwrap().is_none());
}

#[test]
fn a_descriptor_needs_both_a_width_and_a_height() {
    for (width, height) in [(0, 4), (4, 0), (0, 0)] {
        assert!(
            matches!(
                FrameDescriptor::new(1, width, height),
                Err(FrameRingError::Size { width: w, height: h }) if (w, h) == (width, height)
            ),
            "{width}x{height} has no layout"
        );
    }
}
