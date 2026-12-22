//! A typed save read runs its type's `Upgradable` hook with the data version
//! the slot holds, then `on_after_load`: the save's migration hook.

use acacia_tree::{
    SerializationCallbacks, StoredFields, Table, TreeError, TreeObject, TreeReader, TreeWriter, Upgradable,
};

use crate::SaveSystem;

/// The version-1 save, which kept health under `hp`.
#[derive(Debug, Default)]
struct HeroV1 {
    hp: i32,
}

acacia_tree::object_codec!(HeroV1);

impl TreeObject for HeroV1 {
    const NAME: &'static str = "Test.Hero";
    const KEYS: &'static [&'static str] = &["hp"];
    const VERSION: i32 = 1;

    fn write_fields(&mut self, writer: &mut TreeWriter) -> Result<Table, TreeError> {
        let mut table = Table::new();
        acacia_tree::version(&mut table, Self::VERSION);
        writer.field(&mut table, "hp", &mut self.hp)?;
        Ok(table)
    }

    fn read_fields<'a>(
        &mut self,
        reader: &mut TreeReader<'a>,
        table: &'a Table,
        reserved: usize,
    ) -> Result<(), TreeError> {
        let Some(_) = reader.version(table, Self::VERSION)? else {
            return Ok(());
        };
        let mut found = reserved;
        reader.field(table, &mut found, "hp", &[], &mut self.hp)?;
        reader.end_table(table, found, Self::KEYS, false)
    }
}

/// The version-2 save, which keeps health under `health` and notes each hook
/// a read runs.
#[derive(Debug, Default)]
struct Hero {
    health: i32,
    hooks: Vec<String>,
}

acacia_tree::object_codec!(Hero);

impl TreeObject for Hero {
    const NAME: &'static str = "Test.Hero";
    const KEYS: &'static [&'static str] = &["health"];
    const VERSION: i32 = 2;

    fn write_fields(&mut self, writer: &mut TreeWriter) -> Result<Table, TreeError> {
        let mut table = Table::new();
        acacia_tree::version(&mut table, Self::VERSION);
        writer.field(&mut table, "health", &mut self.health)?;
        Ok(table)
    }

    fn read_fields<'a>(
        &mut self,
        reader: &mut TreeReader<'a>,
        table: &'a Table,
        reserved: usize,
    ) -> Result<(), TreeError> {
        let Some(stored) = reader.version(table, Self::VERSION)? else {
            return Ok(());
        };
        let mut found = reserved;
        reader.upgradable_field(table, &mut found, "health", &[], &mut self.health)?;
        reader.upgrade(self, stored, table, reserved != 0);
        self.on_after_load();
        Ok(())
    }
}

impl Upgradable for Hero {
    fn upgrade(&mut self, from_version: i32, stored: &mut StoredFields<'_, '_>) {
        self.hooks.push(format!("upgrade from {from_version}"));
        if from_version < 2
            && let Some(hp) = stored.try_get::<i32>("hp")
        {
            self.health = hp;
        }
    }
}

impl SerializationCallbacks for Hero {
    fn on_after_load(&mut self) {
        self.hooks.push(String::from("after load"));
    }
}

#[test]
fn a_save_read_upgrades_from_the_data_version_its_slot_holds() {
    let dir = tempfile::tempdir().unwrap();
    let saves = SaveSystem::filesystem(dir.path(), 4);
    saves.write("hero", &mut HeroV1 { hp: 30 }, None).unwrap();

    let read = saves.read::<Hero>("hero").unwrap();
    assert_eq!(read.data_version, 1);
    let mut hero = read.data.unwrap();
    assert_eq!(hero.health, 30);
    assert_eq!(hero.hooks, ["upgrade from 1", "after load"]);

    saves.write("hero", &mut hero, None).unwrap();
    let reread = saves.read::<Hero>("hero").unwrap();
    assert_eq!(reread.data_version, 2);
    let reread = reread.data.unwrap();
    assert_eq!(reread.health, 30);
    assert_eq!(reread.hooks, ["upgrade from 2", "after load"]);
}

#[test]
fn a_save_from_a_newer_data_version_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let saves = SaveSystem::filesystem(dir.path(), 4);
    saves.write("hero", &mut Hero::default(), None).unwrap();

    let error = saves.read::<HeroV1>("hero").unwrap_err();

    assert_eq!(
        error.to_string(),
        "$version: version 2 is newer than 1, the newest this build reads."
    );
}
