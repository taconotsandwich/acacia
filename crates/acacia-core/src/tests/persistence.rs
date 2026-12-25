use super::*;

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
