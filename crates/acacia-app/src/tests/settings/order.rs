#[derive(Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct StrictOrderSettings {
    count: u32,
}
impl Resource for StrictOrderSettings {}
impl SettingsProvider for StrictOrderSettings {
    const KEY: &'static str = "strict-order";
    const TYPE_NAME: Option<&'static str> = Some("StrictOrderSettingsAsset");
    fn from_value_table(table: &Table) -> Result<Self, SettingsError> {
        acacia_binary::from_value(Value::Table(table.clone())).map_err(Into::into)
    }
}

#[test]
fn settings_table_order_survives_source_decode_and_binary_bake() {
    let table =
        decode_authored_settings_table(b"[choices.Zulu]\nvalue=1\n[choices.Alpha]\nvalue=2\n")
            .unwrap();
    assert_eq!(
        settings_table_key_order(&table, &["choices"]).unwrap(),
        vec!["Zulu", "Alpha"]
    );
    let bytes = acacia_binary::binary_value::encode(&Value::Table(table)).unwrap();
    let table = decode_settings_table(&bytes).unwrap();
    assert_eq!(
        settings_table_key_order(&table, &["choices"]).unwrap(),
        vec!["Zulu", "Alpha"]
    );
}

#[test]
fn settings_order_metadata_does_not_reach_strict_provider_fields() {
    let mut registry = SettingsRegistry::new();
    registry.register::<StrictOrderSettings>();
    let prepare = registry.descriptors[0].prepare_fn;
    let mut world = World::new();
    let table = decode_authored_settings_table(b"count=7\n").unwrap();
    let apply = prepare(&world, &table).unwrap();
    apply(&mut world);
    assert_eq!(world.resource::<StrictOrderSettings>().count, 7);
    let table = decode_authored_settings_table(b"count=7\nunexpected=1\n").unwrap();
    assert!(prepare(&world, &table).is_err());
}

#[test]
fn a_settings_file_may_name_the_class_that_reads_it() {
    let table =
        decode_authored_settings_table(b"type=\"StrictOrderSettingsAsset\"\ncount=7\n").unwrap();
    assert_eq!(StrictOrderSettings::from_settings_table(&table).unwrap().count, 7);
}

#[test]
fn a_settings_file_naming_another_class_is_rejected() {
    for (authored, message) in [
        (
            "type=\"acacia.app.playersettings\"\ncount=7\n",
            "expected 'StrictOrderSettingsAsset', found 'acacia.app.playersettings'",
        ),
        ("type=3\ncount=7\n", "expected a string"),
    ] {
        let table = decode_authored_settings_table(authored.as_bytes()).unwrap();
        let Err(error) = StrictOrderSettings::from_settings_table(&table) else {
            panic!("{authored} must be rejected");
        };
        assert!(
            matches!(
                &error,
                SettingsError::InvalidValue { field, message: found } if field == "type" && found == message
            ),
            "{error}"
        );
    }
}

#[test]
fn settings_no_class_reads_reject_a_class_name() {
    let mut table = Table::new();
    take_settings_type(&mut table, None).unwrap();
    table.insert("type".into(), Value::String("OtherSettingsAsset".into()));
    let error = OtherConfig::from_settings_table(&table).unwrap_err();
    assert!(
        matches!(
            &error,
            SettingsError::InvalidValue { field, message }
                if field == "type" && message == "no C# class reads these settings, found 'OtherSettingsAsset'"
        ),
        "{error}"
    );
}

#[test]
fn settings_order_reader_rejects_duplicate_paths_even_for_single_key_tables() {
    let mut table = decode_authored_settings_table(b"[choices.Zulu]\nvalue=1\n").unwrap();
    let entries = table
        .get_mut(SETTINGS_TABLE_ORDER_KEY)
        .unwrap()
        .as_array_mut()
        .unwrap();
    entries.push(
        entries
            .iter()
            .find(|entry| {
                entry.as_table().unwrap()["path"]
                    == Value::Array(vec![Value::String("choices".into())])
            })
            .unwrap()
            .clone(),
    );
    assert!(settings_table_key_order(&table, &["choices"]).is_err());
}

#[test]
fn root_key_order_leaves_out_the_order_metadata() {
    let table = decode_authored_settings_table(b"zulu = 1\nalpha = 2\n").unwrap();
    assert_eq!(settings_table_key_order(&table, &[]).unwrap(), vec!["zulu", "alpha"]);
}
