use acacia_app::ProjectSettingsTables;
use acacia_binary::{Table, Value};
use acacia_script_host::test_harness::ScriptHarness;
use acacia_script_rs::script::{ProjectSettings, ProjectSettingsType, data, project_settings};

#[data]
#[project_settings("combat")]
#[derive(Debug, PartialEq)]
struct CombatSettings {
    #[field]
    max_enemies: i32,
}

impl Default for CombatSettings {
    fn default() -> Self {
        Self { max_enemies: 12 }
    }
}

#[project_settings("audio_balance")]
#[data]
#[derive(Default, Debug, PartialEq)]
struct AudioBalanceSettings {
    #[field]
    gain: f32,
}

#[test]
fn project_settings_macro_works_in_either_attribute_order_and_reads_staged_values() {
    assert_eq!(CombatSettings::KEY, "combat");
    assert_eq!(AudioBalanceSettings::KEY, "audio_balance");

    let mut harness = ScriptHarness::new();
    let entity = harness.spawn();

    let defaults = harness.ctx(entity, |ctx| ProjectSettings::get::<CombatSettings>(ctx).unwrap());
    assert_eq!(defaults, CombatSettings { max_enemies: 12 });

    let mut tables = ProjectSettingsTables::new();
    let mut combat = Table::new();
    combat.insert("max_enemies".to_string(), Value::Integer(40));
    tables.insert_table("combat", &combat).unwrap();

    let mut audio = Table::new();
    audio.insert("gain".to_string(), Value::Float(0.75));
    tables.insert_table("audio_balance", &audio).unwrap();
    harness.insert_resource(tables);

    let loaded_combat = harness.ctx(entity, |ctx| ProjectSettings::get::<CombatSettings>(ctx).unwrap());
    assert_eq!(loaded_combat, CombatSettings { max_enemies: 40 });

    let loaded_audio = harness.ctx(entity, |ctx| ProjectSettings::get::<AudioBalanceSettings>(ctx).unwrap());
    assert_eq!(loaded_audio, AudioBalanceSettings { gain: 0.75 });
}
