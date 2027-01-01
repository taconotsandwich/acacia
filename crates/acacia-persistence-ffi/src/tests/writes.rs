//! What a save write carries across the C ABI, and the slot list it hands
//! back: the slot name, the data version and the thumbnail.

use acacia_binary::Value;
use acacia_core::engine::save_slot_info;
use acacia_core::{SaveDocument, SaveThumbnail};
use acacia_ffi_abi::out_value;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::peek_last_error;

use super::{exists, flush_store, take_result, tree, with_temp_save_system};
use crate::{acacia_save_write, acacia_save_write_async, encode_slots, save_system};

/// A thumbnail as the write exports take it: width, height and pixels.
type ThumbnailArgs<'a> = (u32, u32, &'a [u8]);

/// Write `encoded` to the slot named by `slot` with `data_version` and the
/// thumbnail `width`, `height` and `pixels`, through both write exports.
fn write_both_ways(slot: &[u8], encoded: &[u8], data_version: i32, thumbnail: ThumbnailArgs<'_>) -> (StatusCode, u64) {
    let (width, height, pixels) = thumbnail;
    // SAFETY: `slot`, `encoded` and `pixels` are live buffers of their
    // lengths and the metadata count is zero.
    let status = unsafe {
        acacia_save_write(
            slot.as_ptr(),
            slot.len() as u32,
            encoded.as_ptr(),
            encoded.len() as u32,
            data_version,
            std::ptr::null(),
            std::ptr::null(),
            0,
            width,
            height,
            pixels.as_ptr(),
            pixels.len() as u32,
        )
    };
    // SAFETY: as for `acacia_save_write` above.
    let handle = unsafe {
        acacia_save_write_async(
            slot.as_ptr(),
            slot.len() as u32,
            encoded.as_ptr(),
            encoded.len() as u32,
            data_version,
            std::ptr::null(),
            std::ptr::null(),
            0,
            width,
            height,
            pixels.as_ptr(),
            pixels.len() as u32,
        )
    };
    (status, handle)
}

#[test]
fn a_save_write_names_a_bad_slot_version_or_thumbnail() {
    with_temp_save_system(|| {
        let encoded = tree("score", Value::Integer(0));
        let cases: [(&[u8], i32, ThumbnailArgs<'_>, &str); 3] = [
            (b"slot\xff", 0, (0, 0, &[]), "slot: invalid UTF-8 at byte 4"),
            (
                b"slot_0",
                -1,
                (0, 0, &[]),
                "a save data version must not be negative, found -1",
            ),
            (
                b"slot_0",
                0,
                (1, 1, &[1, 2, 3]),
                "a 1x1 save thumbnail holds 4 RGBA8 bytes, found 3",
            ),
        ];
        for (slot, data_version, thumbnail, error) in cases {
            let (status, handle) = write_both_ways(slot, &encoded, data_version, thumbnail);
            assert_eq!((status, handle), (StatusCode::InvalidArgument, 0), "{error}");
            assert_eq!(peek_last_error(), error);
        }

        // The store checks the name, so the async write reports it through
        // its handle.
        let bad_name = "invalid save slot name 'Slot': a slot name is 1 to 64 characters of lowercase ASCII \
                        letters, digits, '-' and '_'";
        let (status, handle) = write_both_ways(b"Slot", &encoded, 0, (0, 0, &[]));
        assert_eq!(status, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), bad_name);
        assert_ne!(handle, 0);
        assert_eq!(take_result(handle).0, StatusCode::InvalidArgument);
        assert_eq!(peek_last_error(), bad_name);
        assert_eq!(out_value(|out| exists("slot_0", out)), (StatusCode::Ok, 0));
    });
}

#[test]
fn a_save_write_with_no_thumbnail_stores_none() {
    with_temp_save_system(|| {
        let encoded = tree("score", Value::Integer(0));
        let (status, handle) = write_both_ways(b"slot_0", &encoded, 0, (0, 0, &[]));
        assert_eq!(status, StatusCode::Ok);
        flush_store();
        assert_eq!(take_result(handle), (StatusCode::Ok, Vec::new(), 0));
        let document = save_system().unwrap().read_raw("slot_0").unwrap().expect("a save");
        assert_eq!(document.thumbnail, None);
    });
}

#[test]
fn the_slot_list_encodes_each_field_little_endian() {
    let slots = [
        save_slot_info(
            "a".to_owned(),
            SaveDocument {
                data_version: 2,
                timestamp_unix_seconds: -3,
                metadata: [("playtime_seconds".to_owned(), "0.1".to_owned())].into(),
                thumbnail: Some(SaveThumbnail::new(1, 1, vec![1, 2, 3, 4]).unwrap()),
                data: Vec::new(),
            },
        )
        .unwrap(),
        save_slot_info(
            "bc".to_owned(),
            SaveDocument {
                timestamp_unix_seconds: 7,
                ..SaveDocument::default()
            },
        )
        .unwrap(),
    ];
    let mut expected = Vec::new();
    expected.extend_from_slice(&2_u32.to_le_bytes());
    expected.extend_from_slice(&1_u32.to_le_bytes());
    expected.extend_from_slice(b"a");
    expected.extend_from_slice(&2_i32.to_le_bytes());
    expected.extend_from_slice(&(-3_i64).to_le_bytes());
    expected.push(1);
    expected.extend_from_slice(&0.1_f64.to_le_bytes());
    expected.extend_from_slice(&1_u32.to_le_bytes());
    expected.extend_from_slice(&16_u32.to_le_bytes());
    expected.extend_from_slice(b"playtime_seconds");
    expected.extend_from_slice(&3_u32.to_le_bytes());
    expected.extend_from_slice(b"0.1");
    expected.push(1);
    expected.extend_from_slice(&1_u32.to_le_bytes());
    expected.extend_from_slice(&1_u32.to_le_bytes());
    expected.extend_from_slice(&[1, 2, 3, 4]);
    expected.extend_from_slice(&2_u32.to_le_bytes());
    expected.extend_from_slice(b"bc");
    expected.extend_from_slice(&0_i32.to_le_bytes());
    expected.extend_from_slice(&7_i64.to_le_bytes());
    expected.push(0);
    expected.extend_from_slice(&0_u32.to_le_bytes());
    expected.push(0);
    assert_eq!(encode_slots(&slots), expected);
}
