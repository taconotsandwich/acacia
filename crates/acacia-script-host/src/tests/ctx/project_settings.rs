#[cfg(not(feature = "std"))]
use crate::test_prelude::*;
use alloc::string::{String, ToString};

use acacia_app::ProjectSettingsTables;
use acacia_binary::{Table, Value};
use acacia_core::{Asset, Resource};
use acacia_ecs::{Access, World, WorldAccess};
use acacia_tree::{TreeError, TreeObject, TreeReader, TreeWriter};

use super::super::{AssetError, DataError, ProjectSettings, ProjectSettingsType, ScriptCtx, ScriptSeams, SettingsSeam};
use crate::mask::Callback;

#[derive(Debug, PartialEq)]
struct CombatSettings {
    max_enemies: i32,
    label: String,
}

impl Default for CombatSettings {
    fn default() -> Self {
        Self {
            max_enemies: 10,
            label: "normal".to_string(),
        }
    }
}

impl Resource for CombatSettings {}
impl Asset for CombatSettings {
    const TYPE_NAME: &'static str = "CombatSettings";
}

acacia_tree::object_codec!(CombatSettings);

impl TreeObject for CombatSettings {
    const NAME: &'static str = "test::CombatSettings";
    const KEYS: &'static [&'static str] = &["max_enemies", "label"];
    const FIELDS: &'static [(&'static str, &'static str)] = &[("max_enemies", "i32"), ("label", "String")];

    fn write_fields(&mut self, writer: &mut TreeWriter) -> Result<Table, TreeError> {
        let mut table = Table::new();
        writer.enter()?;
        writer.field(&mut table, "max_enemies", &mut self.max_enemies)?;
        writer.field(&mut table, "label", &mut self.label)?;
        writer.exit();
        Ok(table)
    }

    fn read_fields(&mut self, reader: &mut TreeReader, table: &Table) -> Result<(), TreeError> {
        let mut found = 0;
        reader.field(table, &mut found, "max_enemies", &[], &mut self.max_enemies)?;
        reader.field(table, &mut found, "label", &[], &mut self.label)?;
        reader.end_table(table, found, Self::KEYS)
    }
}

impl ProjectSettingsType for CombatSettings {
    const KEY: &'static str = "combat";
}

#[test]
fn project_settings_returns_defaults_when_absent() {
    let mut world = World::new();
    let entity = world.spawn();
    let seams = ScriptSeams::default();
    let ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);

    assert_eq!(
        ProjectSettings::get::<CombatSettings>(&ctx),
        Ok(CombatSettings::default())
    );
}

#[test]
fn project_settings_reads_staged_table_in_exclusive_and_declared_callbacks() {
    let mut world = World::new();
    let mut tables = ProjectSettingsTables::new();
    let mut table = Table::new();
    table.insert("max_enemies".to_string(), Value::Integer(25));
    table.insert("label".to_string(), Value::String("hard".to_string()));
    tables.insert_table("combat", &table).unwrap();
    world.insert_resource(tables);

    let entity = world.spawn();
    let seams = ScriptSeams::default();
    let exclusive = ScriptCtx::new(entity, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);
    assert_eq!(
        ProjectSettings::get::<CombatSettings>(&exclusive),
        Ok(CombatSettings {
            max_enemies: 25,
            label: "hard".to_string(),
        })
    );

    let access = Access::new();
    let declared = ScriptCtx::new_declared(
        entity,
        0.0,
        0.0,
        0.0,
        WorldAccess::from_shared(&world),
        &access,
        &seams,
        "test::Reader",
        Callback::Update,
    );
    assert_eq!(
        ProjectSettings::get::<CombatSettings>(&declared),
        Ok(CombatSettings {
            max_enemies: 25,
            label: "hard".to_string(),
        })
    );
}

#[test]
fn project_settings_rejects_unknown_field_in_strict_mode() {
    let mut world = World::new();
    let mut tables = ProjectSettingsTables::new();
    let mut table = Table::new();
    table.insert("bogus".to_string(), Value::Integer(1));
    tables.insert_table("combat", &table).unwrap();
    world.insert_resource(tables);

    let entity = world.spawn();
    let seams = ScriptSeams::default();
    let ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);

    assert!(matches!(
        ProjectSettings::get::<CombatSettings>(&ctx),
        Err(DataError::Tree(_))
    ));
}

#[test]
fn project_settings_reports_unavailable_seam() {
    let mut world = World::new();
    let entity = world.spawn();
    let seams = ScriptSeams::default().with_settings(SettingsSeam::unavailable());
    let ctx = ScriptCtx::new(entity, 0.0, 0.0, 0.0, WorldAccess::from_shared(&world), &seams);

    assert_eq!(
        ProjectSettings::get::<CombatSettings>(&ctx),
        Err(DataError::Asset(AssetError::Unavailable))
    );
}
