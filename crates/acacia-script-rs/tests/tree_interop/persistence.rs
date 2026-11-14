//! The managed `GoldenOptions` and `GoldenSave`, written as the options store and the save
//! system hold them; the options are found in the C#-written options file under the type id
//! both sides derive from the canonical name.

use crate::leaves::TextureAsset;
use crate::support::fixture;
use acacia_core::AssetRef;
use acacia_script_rs::serializable;
use acacia_script_rs::tree::{self, LoadMode, Shared, TreeObject};
use glam::Quat;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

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

/// The managed `GoldenSave`, whose quests share one object through a reference list.
#[serializable(name = "Acacia.Engine.Tests.GoldenSave")]
#[derive(Debug, Default)]
struct GoldenSave {
    level: String,
    stats: GoldenStats,
    flags: HashMap<String, bool>,
    built: HashSet<String>,
    portrait: AssetRef<TextureAsset>,
    facing: Quat,
    quests: Vec<Option<Shared<GoldenQuestRef>>>,
}

/// The managed `GoldenStats` struct.
#[serializable(name = "Acacia.Engine.Tests.GoldenStats")]
#[derive(Debug, Default, PartialEq)]
struct GoldenStats {
    health: i32,
    xp: f64,
}

/// The managed `IGoldenQuest` contract.
#[serializable(reference, name = "Acacia.Engine.Tests.IGoldenQuest")]
#[derive(Debug)]
enum GoldenQuestRef {
    Quest(GoldenQuest),
}

/// The managed `GoldenQuest : IGoldenQuest`.
#[serializable(name = "Acacia.Engine.Tests.GoldenQuest")]
#[derive(Debug, Default, PartialEq)]
struct GoldenQuest {
    name: String,
    stage: i32,
}

fn golden_save() -> GoldenSave {
    let dragon = Shared::new(GoldenQuestRef::Quest(GoldenQuest {
        name: String::from("dragon"),
        stage: 2,
    }));
    GoldenSave {
        level: String::from("forest"),
        stats: GoldenStats {
            health: 80,
            xp: 42.25,
        },
        flags: HashMap::from([
            (String::from("met_king"), true),
            (String::from("saw_ending"), false),
        ]),
        built: HashSet::from([String::from("mill"), String::from("forge")]),
        portrait: AssetRef::from_uuid(
            Uuid::parse_str("6f9619ff-8b86-d011-b42d-00cf4fc964ff").expect("uuid"),
        ),
        facing: Quat::IDENTITY,
        quests: vec![Some(dragon.clone()), Some(dragon)],
    }
}

#[test]
fn a_save_writes_and_reads_the_csharp_fixture_with_one_shared_quest() {
    let bytes = fixture("persistence/save.aval");
    assert_eq!(tree::write(&mut golden_save()).expect("writes"), bytes);
    let mut read: GoldenSave = tree::read(&bytes, LoadMode::Strict).expect("reads");
    assert_eq!(
        (read.level.as_str(), read.facing),
        ("forest", Quat::IDENTITY)
    );
    let [Some(first), Some(second)] = &read.quests[..] else {
        panic!("two quests");
    };
    assert!(first.ptr_eq(second));
    {
        let guard = first.borrow();
        let GoldenQuestRef::Quest(quest) = &*guard;
        assert_eq!(quest.name, "dragon");
    }
    assert_eq!(tree::write(&mut read).expect("rewrites"), bytes);
}
