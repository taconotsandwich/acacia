//! Instruction counts for a game's save slots and options, through the
//! `SaveSystem` a desktop player runs: files under a folder of its own, with
//! and without the protection layer. What the kernel does for a file, and
//! the wait for the disk, are not counted.

use std::collections::BTreeMap;
use std::hint::black_box;
use std::time::Duration;

use acacia_benchmark_support::{Instructions, criterion_case, criterion_parameterized_cases};
use acacia_storage::{
    AutoSaveConfig, FilesystemBackend, Options, PersistenceEncryption, PersistenceIntegrity, PersistenceProtection,
    ProtectedBackend, SaveMetadata, SaveSystem, SaveThumbnail,
};
use acacia_tree::{Table, TreeError, TreeObject, TreeReader, TreeWriter};
use criterion::{BatchSize, Criterion, criterion_main};
use tempfile::TempDir;

/// A stored type as the `#[serializable]` derive writes it: a table of the
/// fields in key order, each under its own name.
macro_rules! stored {
    ($type:ident, $name:literal, [$($field:ident),+ $(,)?]) => {
        acacia_tree::object_codec!($type);

        impl TreeObject for $type {
            const NAME: &'static str = $name;
            const KEYS: &'static [&'static str] = &[$(stringify!($field)),+];

            fn write_fields(&mut self, writer: &mut TreeWriter) -> Result<Table, TreeError> {
                let mut table = Table::new();
                acacia_tree::version(&mut table, Self::VERSION);
                writer.enter()?;
                $(writer.field(&mut table, stringify!($field), &mut self.$field)?;)+
                writer.exit();
                Ok(table)
            }

            fn read_fields(&mut self, reader: &mut TreeReader, table: &Table) -> Result<(), TreeError> {
                let Some(_) = reader.version(table, Self::VERSION)? else {
                    return Ok(());
                };
                let mut found = 0;
                $(reader.field(table, &mut found, stringify!($field), &[], &mut self.$field)?;)+
                reader.end_table(table, found, Self::KEYS)
            }
        }
    };
}

// ---------------------------------------------------------------------------
// The save
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
struct Player {
    experience: i64,
    health: f32,
    level: i32,
    name: String,
    x: f32,
    y: f32,
    z: f32,
}

stored!(Player, "Bench.Player", [experience, health, level, name, x, y, z]);

#[derive(Clone, Debug, Default, PartialEq)]
struct Item {
    count: i32,
    durability: f32,
    kind: String,
}

stored!(Item, "Bench.Item", [count, durability, kind]);

#[derive(Clone, Debug, Default, PartialEq)]
struct PlacedObject {
    health: i32,
    open: bool,
    prefab: String,
    x: f32,
    y: f32,
    yaw: f32,
    z: f32,
}

stored!(PlacedObject, "Bench.PlacedObject", [health, open, prefab, x, y, yaw, z]);

#[derive(Clone, Debug, Default, PartialEq)]
struct SavedGame {
    inventory: Vec<Item>,
    objects: Vec<PlacedObject>,
    player: Player,
    quests: BTreeMap<String, i32>,
}

stored!(SavedGame, "Bench.SavedGame", [inventory, objects, player, quests]);

/// How much of a game a save holds.
#[derive(Clone, Copy)]
struct Size {
    items: usize,
    quests: usize,
    objects: usize,
}

/// A level's worth of objects the player changed.
const USUAL: Size = Size {
    items: 60,
    quests: 40,
    objects: 500,
};
/// An open world late in a game that keeps everything the player built.
const LARGE: Size = Size {
    items: 400,
    quests: 300,
    objects: 20_000,
};

fn saved_game(size: Size) -> SavedGame {
    SavedGame {
        inventory: (0..size.items)
            .map(|index| Item {
                count: 1 + (index % 99) as i32,
                durability: (index % 8) as f32 / 8.0,
                kind: format!("items/kind-{:03}", index % 120),
            })
            .collect(),
        objects: (0..size.objects)
            .map(|index| PlacedObject {
                health: (index % 100) as i32,
                open: index % 3 == 0,
                prefab: format!("props/building-{:02}", index % 40),
                x: (index % 200) as f32 * 1.5,
                y: (index % 7) as f32 * 0.25,
                yaw: (index % 16) as f32 * 0.375,
                z: (index / 200) as f32 * 1.5,
            })
            .collect(),
        player: Player {
            experience: 184_250,
            health: 72.5,
            level: 31,
            name: "Aria".to_owned(),
            x: 120.5,
            y: 3.25,
            z: -48.75,
        },
        quests: (0..size.quests)
            .map(|index| (format!("quests/chapter-{:03}", index), (index % 5) as i32))
            .collect(),
    }
}

/// What a load menu shows of a save: a few pairs and a small picture.
fn metadata() -> SaveMetadata {
    const WIDTH: u32 = 256;
    const HEIGHT: u32 = 144;
    let pixels = (0..WIDTH * HEIGHT)
        .flat_map(|index| [(index % 251) as u8, (index % 241) as u8, (index % 239) as u8, 255])
        .collect();
    SaveMetadata::default()
        .with_custom("character", "Aria")
        .with_custom("location", "Harbor of the Third Tide")
        .with_playtime_seconds(45_296.5)
        .with_thumbnail(SaveThumbnail::new(WIDTH, HEIGHT, pixels).expect("the thumbnail's pixels match its size"))
}

// ---------------------------------------------------------------------------
// The store
// ---------------------------------------------------------------------------

const MAX_SLOTS: u32 = 100;
/// The slot the write and read cases use, among the others a player keeps.
const SLOT: &str = "slot-03";
const KEPT_SLOTS: usize = 8;

/// A store in a folder that lasts as long as the store.
struct Store {
    saves: SaveSystem,
    folder: TempDir,
}

impl Store {
    fn new(protected: bool) -> Self {
        let folder = tempfile::tempdir().expect("create the save folder");
        let files = FilesystemBackend::new(folder.path());
        let saves = if protected {
            let protection = PersistenceProtection::new(
                PersistenceEncryption::Aes256Gcm,
                PersistenceIntegrity::HmacSha256,
                "the benchmark's secret",
            )
            .expect("the protection has a secret");
            SaveSystem::new(ProtectedBackend::new(files, protection), MAX_SLOTS)
        } else {
            SaveSystem::new(files, MAX_SLOTS)
        };
        Self { saves, folder }
    }

    /// A store that holds `slots` saves of `size`.
    fn with_saves(protected: bool, slots: usize, size: Size) -> Self {
        let store = Self::new(protected);
        let (mut game, metadata) = (saved_game(size), metadata());
        for slot in 0..slots {
            store
                .saves
                .write(&format!("slot-{slot:02}"), &mut game, Some(&metadata))
                .expect("write a save");
        }
        store
    }
}

#[derive(Clone, Copy)]
struct SlotCase {
    size: Size,
    protected: bool,
}

const fn slot_case(size: Size, protected: bool) -> SlotCase {
    SlotCase { size, protected }
}

fn write_cases(c: &mut Criterion<Instructions>) {
    let mut group = c.benchmark_group("saves/write");
    criterion_parameterized_cases!(
        group,
        [
            ("saves.write.usual", slot_case(USUAL, false)),
            ("saves.write.large", slot_case(LARGE, false)),
            ("saves.write-protected.usual", slot_case(USUAL, true)),
            ("saves.write-protected.large", slot_case(LARGE, true)),
        ],
        |b, &case: &SlotCase| {
            let store = Store::with_saves(case.protected, KEPT_SLOTS, Size { objects: 1, ..USUAL });
            let metadata = metadata();
            b.iter_batched_ref(
                || saved_game(case.size),
                |game| store.saves.write(SLOT, game, Some(&metadata)).expect("write the save"),
                BatchSize::PerIteration,
            );
            let read = store.saves.read::<SavedGame>(SLOT).expect("read the save back");
            assert!(
                read.is_some_and(|save| save.data == saved_game(case.size)),
                "the slot holds the game written"
            );
            assert_eq!(store.saves.list_slots().expect("list the slots").len(), KEPT_SLOTS);
        },
    );
    group.finish();
}

fn read_cases(c: &mut Criterion<Instructions>) {
    let mut group = c.benchmark_group("saves/read");
    criterion_parameterized_cases!(
        group,
        [
            ("saves.read.usual", slot_case(USUAL, false)),
            ("saves.read.large", slot_case(LARGE, false)),
            ("saves.read-protected.usual", slot_case(USUAL, true)),
            ("saves.read-protected.large", slot_case(LARGE, true)),
        ],
        |b, &case: &SlotCase| {
            let store = Store::with_saves(case.protected, KEPT_SLOTS, case.size);
            let mut read = None;
            b.iter_batched(
                || (),
                |()| {
                    read = store
                        .saves
                        .read::<SavedGame>(SLOT)
                        .expect("read the save")
                        .map(|save| save.data)
                },
                BatchSize::PerIteration,
            );
            assert!(read == Some(saved_game(case.size)), "the read returns the game saved");
        },
    );
    group.finish();
}

fn list_cases(c: &mut Criterion<Instructions>) {
    let mut group = c.benchmark_group("saves/list");
    criterion_parameterized_cases!(
        group,
        [("saves.list.slots-8", 8), ("saves.list.slots-64", 64)],
        |b, &slots: &usize| {
            let store = Store::with_saves(false, slots, USUAL);
            let mut listed = Vec::new();
            b.iter_batched(
                || (),
                |()| listed = store.saves.list_slots().expect("list the slots"),
                BatchSize::PerIteration,
            );
            assert_eq!(listed.len(), slots);
            assert!(listed.iter().all(|slot| slot.thumbnail == metadata().thumbnail));
        },
    );
    group.finish();
}

// ---------------------------------------------------------------------------
// What a frame does
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
struct AudioOptions {
    effects: f32,
    language: String,
    master: f32,
    music: f32,
    subtitles: bool,
    voice: f32,
}

stored!(
    AudioOptions,
    "Bench.AudioOptions",
    [effects, language, master, music, subtitles, voice]
);

#[derive(Clone, Debug, Default, PartialEq)]
struct ControlOptions {
    bindings: BTreeMap<String, String>,
    invert_y: bool,
    sensitivity: f32,
}

stored!(
    ControlOptions,
    "Bench.ControlOptions",
    [bindings, invert_y, sensitivity]
);

fn audio_options() -> AudioOptions {
    AudioOptions {
        effects: 0.75,
        language: "en-GB".to_owned(),
        master: 0.5,
        music: 0.25,
        subtitles: true,
        voice: 1.0,
    }
}

fn control_options() -> ControlOptions {
    ControlOptions {
        bindings: (0..24)
            .map(|action| (format!("action-{action:02}"), format!("keyboard/key-{action:02}")))
            .collect(),
        invert_y: true,
        sensitivity: 1.25,
    }
}

const OPTIONS_FRAMES: usize = 60;
const IDLE_FRAMES: usize = 1000;
const FRAME: f32 = 1.0 / 60.0;

fn frame_cases(c: &mut Criterion<Instructions>) {
    let mut group = c.benchmark_group("saves/frame");
    criterion_case!(group, "saves.options-read.frames-60", |b| {
        let store = Store::new(false);
        let options: Options = store.saves.options();
        options.save(&mut audio_options()).expect("save the audio options");
        options.save(&mut control_options()).expect("save the control options");
        store
            .saves
            .flush(Duration::from_secs(60))
            .expect("the options reach their file");
        // A store built over the file, as the next start of the game builds it.
        let options = SaveSystem::filesystem(store.folder.path(), MAX_SLOTS).options();
        let mut read = (AudioOptions::default(), ControlOptions::default());
        b.iter_batched(
            || (),
            |()| {
                for _ in 0..OPTIONS_FRAMES {
                    read = black_box((
                        options.get().expect("read the audio options"),
                        options.get().expect("read the control options"),
                    ));
                }
            },
            BatchSize::PerIteration,
        );
        assert_eq!(read, (audio_options(), control_options()));
    });
    // What the runtime's persistence systems call each frame, with an
    // auto-save set whose time has not come.
    criterion_case!(group, "saves.idle.frames-1000", |b| {
        let store = Store::new(false);
        store
            .saves
            .configure_auto_save(Some(
                AutoSaveConfig::new(SLOT, || Ok(saved_game(USUAL)))
                    .with_interval_seconds(FRAME * IDLE_FRAMES as f32 * 2.0),
            ))
            .expect("configure the auto-save");
        let mut started = 0;
        b.iter_batched(
            || (),
            |()| {
                for _ in 0..IDLE_FRAMES {
                    started += usize::from(
                        store
                            .saves
                            .tick_auto_save(black_box(FRAME))
                            .expect("tick the auto-save"),
                    );
                    black_box(store.saves.take_failed_writes());
                }
            },
            BatchSize::PerIteration,
        );
        assert_eq!(started, 0, "no idle frame saves");
        let due = FRAME * IDLE_FRAMES as f32 * 1.5;
        assert!(
            store.saves.tick_auto_save(due).expect("tick the auto-save"),
            "the idle frames count toward the next auto-save"
        );
    });
    group.finish();
}

fn benchmark_suite(c: &mut Criterion<Instructions>) {
    write_cases(c);
    read_cases(c);
    list_cases(c);
    frame_cases(c);
}

acacia_benchmark_support::instruction_group!(benches, benchmark_suite);
criterion_main!(benches);
