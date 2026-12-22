use alloc::sync::Arc;
use core::cell::Cell;

use super::*;

type Outcome = Arc<Mutex<Option<Result<u32, PersistenceError>>>>;

/// A handle whose operation finishes when the test fills its outcome.
struct Pending(Outcome);

impl SaveTaskHandle<u32> for Pending {
    fn is_done(&self) -> bool {
        self.0.lock().is_some()
    }

    fn try_take(&mut self) -> Option<Result<u32, PersistenceError>> {
        self.0.lock().take()
    }
}

fn pending() -> (SaveTask<u32>, Outcome) {
    let outcome = Outcome::default();
    (SaveTask::from_handle(Pending(outcome.clone())), outcome)
}

fn assert_send_sync<T: Send + Sync>() {}

#[test]
fn a_task_is_send_and_sync_for_any_send_output() {
    assert_send_sync::<SaveTask<Cell<u8>>>();
}

#[test]
fn a_ready_task_is_done_and_hands_back_its_result() {
    let task = SaveTask::ready(Ok(5_u32));
    assert!(task.is_done());
    assert_eq!(task.try_take().ok(), Some(Ok(5)));
}

#[test]
fn a_pending_task_hands_itself_back_until_its_operation_finishes() {
    let (task, outcome) = pending();
    assert!(!task.is_done());
    let Err(task) = task.try_take() else {
        panic!("the operation has not finished");
    };

    *outcome.lock() = Some(Err(PersistenceError::IO("disk full".into())));
    assert!(task.is_done());
    assert_eq!(
        task.try_take().ok(),
        Some(Err(PersistenceError::IO("disk full".into())))
    );
}

#[test]
fn map_runs_once_the_operation_finishes() {
    let (task, outcome) = pending();
    let doubled = task.map(|value| Ok(value * 2));
    assert!(!doubled.is_done());
    let Err(doubled) = doubled.try_take() else {
        panic!("the operation has not finished");
    };

    *outcome.lock() = Some(Ok(21));
    assert!(doubled.is_done());
    assert_eq!(doubled.try_take().ok(), Some(Ok(42)));
}

#[test]
fn map_passes_an_error_through_and_can_fail_itself() {
    let failed = SaveTask::<u32>::ready(Err(PersistenceError::NotConfigured))
        .map(|_| -> Result<u32, PersistenceError> { panic!("map never sees a failed operation") });
    assert_eq!(failed.try_take().ok(), Some(Err(PersistenceError::NotConfigured)));

    let refused =
        SaveTask::ready(Ok(1_u32)).map(|_| Err::<u32, _>(PersistenceError::InvalidArgument("refused".into())));
    assert_eq!(
        refused.try_take().ok(),
        Some(Err(PersistenceError::InvalidArgument("refused".into())))
    );
}

#[test]
fn a_slot_name_is_lowercase_letters_digits_dashes_and_underscores() {
    let longest = "a".repeat(MAX_SLOT_NAME_LEN);
    for name in ["a", "slot_0", "quick-save", "9", "_", "-", longest.as_str()] {
        assert_eq!(validate_slot_name(name), Ok(()), "{name}");
    }
    let too_long = "a".repeat(MAX_SLOT_NAME_LEN + 1);
    for name in ["", "Slot", "slot 1", "slot.bin", "../a", "a/b", "é", too_long.as_str()] {
        assert_eq!(
            validate_slot_name(name),
            Err(PersistenceError::InvalidSlotName(name.to_string())),
            "{name}"
        );
    }
}

#[test]
fn a_thumbnail_holds_exactly_its_pixels() {
    let thumbnail = SaveThumbnail::new(2, 1, alloc::vec![1, 2, 3, 4, 5, 6, 7, 8]).unwrap();
    assert_eq!(
        (thumbnail.width(), thumbnail.height(), thumbnail.pixels()),
        (2, 1, &[1, 2, 3, 4, 5, 6, 7, 8][..])
    );

    let short = SaveThumbnail::new(1, 1, alloc::vec![0; 3]).unwrap_err();
    assert_eq!(short.to_string(), "a 1x1 save thumbnail holds 4 RGBA8 bytes, found 3");
    let long = SaveThumbnail::new(1, 1, alloc::vec![0; 5]).unwrap_err();
    assert_eq!(long.to_string(), "a 1x1 save thumbnail holds 4 RGBA8 bytes, found 5");
    for (width, height) in [(0, 1), (1, 0), (0, 0)] {
        let empty = SaveThumbnail::new(width, height, alloc::vec![]).unwrap_err();
        assert_eq!(
            empty.to_string(),
            alloc::format!("a save thumbnail is at least one pixel on each side, found {width}x{height}")
        );
    }
    let overflow = SaveThumbnail::new(u32::MAX, u32::MAX, alloc::vec![0; 4]);
    assert!(matches!(overflow, Err(PersistenceError::InvalidArgument(_))));
}

#[test]
fn a_payload_flattens_its_metadata_and_keeps_its_thumbnail_apart() {
    let thumbnail = SaveThumbnail::new(1, 1, alloc::vec![9, 9, 9, 9]).unwrap();
    let metadata = SaveMetadata {
        custom: BTreeMap::from([(String::from("chapter"), String::from("3"))]),
        playtime_seconds: Some(1.5),
        thumbnail: Some(thumbnail.clone()),
    };

    let payload = SavePayload::new(alloc::vec![7], 4, Some(&metadata)).unwrap();

    assert_eq!(payload.data, alloc::vec![7]);
    assert_eq!(payload.data_version, 4);
    assert_eq!(
        payload.metadata,
        BTreeMap::from([
            (String::from("chapter"), String::from("3")),
            (String::from("playtime_seconds"), String::from("1.5")),
        ])
    );
    assert_eq!(payload.thumbnail, Some(thumbnail));
    assert_eq!(SavePayload::new(alloc::vec![], 0, None), Ok(SavePayload::default()));
}

#[test]
fn a_payload_refuses_a_negative_version_and_bad_metadata() {
    assert_eq!(
        SavePayload::new(alloc::vec![], -1, None),
        Err(PersistenceError::InvalidArgument(String::from(
            "a save data version must not be negative, found -1"
        )))
    );
    for playtime in [-1.0, f32::NAN, f32::INFINITY] {
        let metadata = SaveMetadata {
            playtime_seconds: Some(playtime),
            ..SaveMetadata::default()
        };
        assert!(
            matches!(
                SavePayload::new(alloc::vec![], 0, Some(&metadata)),
                Err(PersistenceError::InvalidArgument(_))
            ),
            "{playtime}"
        );
    }
    let blank = SaveMetadata {
        custom: BTreeMap::from([(String::from(" "), String::new())]),
        ..SaveMetadata::default()
    };
    assert!(matches!(
        SavePayload::new(alloc::vec![], 0, Some(&blank)),
        Err(PersistenceError::InvalidArgument(_))
    ));
}
