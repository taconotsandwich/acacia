// ---- Data-asset [Reference] fields: the implementation picker ----

const APPLY_DAMAGE: &str = "Game.ApplyDamageAction";
const APPLY_HEAL: &str = "Game.ApplyHealAction";
const BURN_FIRE: &str = "Game.Burn<Game.Fire>";

const HEAL_ACTION: &str = "type = \"AbilityData\"\n\n[action]\ntype = \"ApplyHealAction\"\namount = 4.0\n";

fn reference_type_id(full_name: &str) -> u64 {
    xxhash_rust::xxh64::xxh64(full_name.as_bytes(), 0)
}

fn reference_type_json(declared_type: &str, implementers: &[&str]) -> String {
    let implementers = implementers
        .iter()
        .map(|name| {
            format!(
                r#"{{ "full_name": "{name}", "type_id": {} }}"#,
                reference_type_id(name)
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        r#"{{ "kind": "reference", "contract": {{ "declared_type": "{declared_type}", "implementers": [{implementers}] }} }}"#
    )
}

/// `AbilityData` with a reference, a reference with a generic implementation,
/// and a list of references.
fn ability_manifest() -> String {
    let action = reference_type_json("Game.AbilityAction", &[APPLY_DAMAGE, APPLY_HEAL]);
    let effect = reference_type_json("Game.IEffect<Game.Fire>", &[BURN_FIRE]);
    format!(
        r#"{{
    "schemaVersion": {DATA_MANIFEST_SCHEMA},
    "types": [{{
        "fullName": "Game.AbilityData",
        "name": "AbilityData",
        "typeId": {type_id},
        "fields": [
            {{ "name": "action", "tomlKey": "action", "type": {action} }},
            {{ "name": "effect", "tomlKey": "effect", "type": {effect} }},
            {{ "name": "onHit", "tomlKey": "onHit", "type": {{ "kind": "array", "element": {effect} }} }}
        ]
    }}]
}}"#,
        type_id = reference_type_id("Game.AbilityData")
    )
}

fn ability_asset(
    contents: &str,
) -> (
    tempfile::TempDir,
    EditorState,
    acacia_import::ProjectImportService,
    String,
    PathBuf,
) {
    project_with_data_asset(
        Some(&ability_manifest()),
        "assets/data/fireball.acaciadata",
        contents,
    )
}

fn reference_row<'a>(rows: &'a [InspectorField], key: &str) -> &'a InspectorField {
    rows.iter()
        .find(|row| row.group == "AbilityData" && row.field_key == key)
        .unwrap()
}

fn read_table(path: &Path) -> acacia_binary::Table {
    toml::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn pick(
    service: &acacia_import::ProjectImportService,
    state: &mut EditorState,
    asset_id: &str,
    key: &str,
    full_name: &str,
) -> Result<AssetFilesystemOperation, EditorProjectError> {
    let value = reference_type_id(full_name).to_string();
    set_project_asset_field_journaled(service, state, asset_id, key, &value)
}

#[test]
fn data_asset_reference_row_picks_among_the_implementations_of_its_base() {
    let (_temp, state, _service, asset_id, _file) = ability_asset(HEAL_ACTION);
    let rows = inspector_rows_for(&state, &asset_id);

    let action = reference_row(&rows, "action");
    assert_eq!(action.editor_kind, "reference-type");
    assert!(action.editable);
    assert_eq!(action.value, APPLY_HEAL);
    assert_eq!(action.enum_variants, ["Not set", APPLY_DAMAGE, APPLY_HEAL]);
    assert_eq!(
        action.option_values,
        [
            "0".to_string(),
            reference_type_id(APPLY_DAMAGE).to_string(),
            reference_type_id(APPLY_HEAL).to_string(),
        ]
    );

    // An absent reference is null.
    let effect = reference_row(&rows, "effect");
    assert_eq!(effect.value, "Not set");
    assert_eq!(effect.enum_variants, ["Not set", BURN_FIRE]);
    // A list of references takes elements like every other array.
    assert_eq!(reference_row(&rows, "onHit").editor_kind, "array-header");
}

#[test]
fn a_reference_in_a_list_shows_its_implementation_but_does_not_pick() {
    let (_temp, mut state, service, asset_id, _file) =
        ability_asset("type = \"AbilityData\"\n\n[[onHit]]\ntype = \"Burn\"\n");
    let rows = inspector_rows_for(&state, &asset_id);

    let element = reference_row(&rows, "onHit[0]");
    assert_eq!(element.editor_kind, "none");
    assert_eq!(element.value, BURN_FIRE);
    let err = pick(&service, &mut state, &asset_id, "onHit[0]", BURN_FIRE).unwrap_err();
    assert!(
        matches!(err, EditorProjectError::InvalidDataFieldValue { .. }),
        "{err}"
    );
}

#[test]
fn data_asset_reference_row_reads_canonical_and_unknown_type_names() {
    let (_temp, state, _service, asset_id, _file) = ability_asset(
        "type = \"AbilityData\"\n\n[action]\ntype = \"Game.ApplyDamageAction\"\n\n[effect]\ntype = \"Freeze\"\n",
    );
    let rows = inspector_rows_for(&state, &asset_id);

    assert_eq!(reference_row(&rows, "action").value, APPLY_DAMAGE);
    assert_eq!(reference_row(&rows, "effect").value, "Unknown type 'Freeze'");
}

#[test]
fn picking_a_reference_implementation_writes_a_fresh_instance_of_it() {
    let (_temp, mut state, service, asset_id, file) = ability_asset(HEAL_ACTION);

    let op = pick(&service, &mut state, &asset_id, "action", APPLY_DAMAGE).unwrap();

    // The new instance has only its type key: the heal action's amount is gone.
    let table = read_table(&file);
    let action = table.get("action").and_then(acacia_binary::Value::as_table).unwrap();
    assert_eq!(action.len(), 1);
    assert_eq!(
        action.get("type").and_then(acacia_binary::Value::as_str),
        Some("ApplyDamageAction")
    );
    assert_eq!(
        reference_row(&inspector_rows_for(&state, &asset_id), "action").value,
        APPLY_DAMAGE
    );

    op.undo(&service).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), HEAL_ACTION);
    op.redo(&service).unwrap();
    assert!(std::fs::read_to_string(&file)
        .unwrap()
        .contains("type = \"ApplyDamageAction\""));
}

#[test]
fn picking_a_generic_reference_implementation_writes_its_short_name() {
    let (_temp, mut state, service, asset_id, file) = ability_asset(HEAL_ACTION);

    pick(&service, &mut state, &asset_id, "effect", BURN_FIRE).unwrap();

    let table = read_table(&file);
    let effect = table.get("effect").and_then(acacia_binary::Value::as_table).unwrap();
    assert_eq!(
        effect.get("type").and_then(acacia_binary::Value::as_str),
        Some("Burn")
    );
    assert_eq!(
        reference_row(&inspector_rows_for(&state, &asset_id), "effect").value,
        BURN_FIRE
    );
}

#[test]
fn picking_the_held_implementation_keeps_its_values_and_none_removes_it() {
    let (_temp, mut state, service, asset_id, file) = ability_asset(HEAL_ACTION);

    let op = pick(&service, &mut state, &asset_id, "action", APPLY_HEAL).unwrap();
    assert!(!op.has_effect());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), HEAL_ACTION);

    set_project_asset_field_journaled(&service, &mut state, &asset_id, "action", "0").unwrap();
    assert!(!read_table(&file).contains_key("action"));
    assert_eq!(
        reference_row(&inspector_rows_for(&state, &asset_id), "action").value,
        "Not set"
    );
}

#[test]
fn picking_a_type_outside_the_reference_contract_is_an_error() {
    let (_temp, mut state, service, asset_id, file) = ability_asset(HEAL_ACTION);

    let err = pick(&service, &mut state, &asset_id, "action", BURN_FIRE).unwrap_err();
    assert!(
        matches!(
            &err,
            EditorProjectError::InvalidDataFieldValue { field, message }
                if field == "action" && message.contains("does not implement 'Game.AbilityAction'")
        ),
        "{err}"
    );
    let err = set_project_asset_field_journaled(&service, &mut state, &asset_id, "action", "Heal")
        .unwrap_err();
    assert!(matches!(
        err,
        EditorProjectError::InvalidDataFieldValue { .. }
    ));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), HEAL_ACTION);
}

#[test]
fn create_data_asset_leaves_reference_fields_null() {
    let (temp, mut state, service) = project_for_create(Some(&ability_manifest()));

    let (_, (relative_path, _)) =
        create_data_asset(&service, &mut state, "AbilityData", "Fireball").unwrap();

    // A null reference is an absent key; the loader rejects any other value.
    let body =
        std::fs::read_to_string(temp.path().join("sample-project").join(relative_path)).unwrap();
    assert_eq!(body, "type = \"AbilityData\"\n\nonHit = []\n");
}
