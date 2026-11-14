//! The managed `GoldenOptions`, written as the options store holds it, and found in the
//! C#-read options file under the type id both sides derive from the canonical name.

use crate::support::fixture;
use acacia_script_rs::serializable;
use acacia_script_rs::tree::{self, LoadMode, TreeObject};

#[serializable(name = "Acacia.Engine.Tests.GoldenOptions", rename_all = "camelCase")]
#[derive(Debug, PartialEq)]
struct GoldenOptions {
    master_volume: f32,
    quality: String,
}

impl Default for GoldenOptions {
    fn default() -> Self {
        Self {
            master_volume: 1.0,
            quality: String::from("high"),
        }
    }
}

fn sample() -> GoldenOptions {
    GoldenOptions {
        master_volume: 0.5,
        quality: String::from("ultra"),
    }
}

#[test]
fn options_write_and_read_the_csharp_fixture() {
    let bytes = fixture("persistence/options.aval");
    assert_eq!(tree::write(&mut sample()).expect("writes"), bytes);
    let mut read: GoldenOptions = tree::read(&bytes, LoadMode::Strict).expect("reads");
    assert_eq!(read, sample());
    assert_eq!(tree::write(&mut read).expect("rewrites"), bytes);
}

/// The options file: magic, format, then entries of u64 type id, i64 timestamp and a
/// length-prefixed payload.
fn options_entries(bytes: &[u8]) -> Vec<(u64, Vec<u8>)> {
    let mut rest = bytes;
    let mut take = |length: usize| {
        let (head, tail) = rest.split_at(length);
        rest = tail;
        head.to_vec()
    };
    assert_eq!(take(4), b"ACOP");
    assert_eq!(take(4), 1u32.to_le_bytes());
    let count = u32::from_le_bytes(take(4).try_into().expect("count"));
    let mut entries = Vec::new();
    for _ in 0..count {
        let type_id = u64::from_le_bytes(take(8).try_into().expect("type id"));
        take(8);
        let length = u32::from_le_bytes(take(4).try_into().expect("length"));
        entries.push((type_id, take(length as usize)));
    }
    entries
}

#[test]
fn the_options_file_keys_the_payload_by_the_derived_type_id() {
    let entries = options_entries(&fixture("storage/options.acop"));
    let payload = entries
        .iter()
        .find(|(type_id, _)| *type_id == GoldenOptions::TYPE_ID)
        .map(|(_, payload)| payload.clone())
        .expect("an entry under the GoldenOptions type id");
    assert_eq!(payload, fixture("persistence/options.aval"));
}
