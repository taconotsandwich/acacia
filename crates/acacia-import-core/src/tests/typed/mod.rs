use super::*;
use acacia_asset::{AssetRegistryError, ImportResult};
use acacia_core::AssetId;
use std::{fs, path::Path};

fn import_source(contents: &str) -> Result<ImportResult, AssetRegistryError> {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("authored.acaciadata");
    fs::write(&source, contents).unwrap();
    let context = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        source.to_string_lossy().to_string(),
        dir.path().join("cache").to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );
    let source = AcaciaDataSource::parse(context.source_path(), contents)?;
    bake_typed_acaciadata(&context, source.type_name()?, source)
}

#[test]
fn typed_data_rejects_non_finite_numbers_and_names_the_key() {
    for (contents, key) in [
        ("type = \"Stats\"\nspeed = nan\n", "`speed`"),
        ("type = \"Stats\"\n[limits]\nmax = inf\n", "`limits.max`"),
        ("type = \"Stats\"\npoints = [1.0, -inf]\n", "`points[1]`"),
        (
            "type = \"Stats\"\n[[waves]]\nscale = 1.0\n[[waves]]\nscale = -nan\n",
            "`waves[1].scale`",
        ),
    ] {
        let error = import_source(contents).expect_err("a non-finite number must be rejected");
        let message = error.to_string();
        assert!(message.contains(key), "{message}");
        assert!(message.contains("must be a finite number"), "{message}");
    }

    import_source("type = \"Stats\"\nspeed = 1.5\npoints = [1.0, 2]\n").expect("finite numbers import");
}

/// A data asset's fields can name other assets at any depth. Each named id is a
/// reference of the output once, apart from the output's own id and the ids it
/// already depends on.
#[test]
fn typed_data_output_references_the_assets_its_value_names() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("quest.acaciadata");
    fs::write(&source, "type = \"QuestData\"\n").unwrap();
    let quest = AssetId::new();
    let context = acacia_import_test_support::requests::execute_request(
        quest,
        source.to_string_lossy().to_string(),
        dir.path().join("cache").to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );
    let (texture, journal, material) = (AssetId::new(), AssetId::new(), AssetId::new());
    let contents = format!(
        "type = \"QuestData\"\nicon = \"{texture}\"\nnext = \"{journal}\"\nitself = \"{quest}\"\n\
         [[steps]]\nicon = \"{texture}\"\nmaterial = \"{material}\"\nnote = \"not an id\"\n"
    );
    let value = AcaciaDataSource::parse(context.source_path(), &contents)
        .unwrap()
        .deserialize()
        .unwrap();

    let output = write_typed_acaciadata_output(&context, quest, None, "QuestData".to_string(), value, vec![material])
        .expect("a data asset that names other assets imports");

    assert_eq!(output.dependencies, [material]);
    let mut expected = vec![texture, journal];
    expected.sort_by_key(AssetId::value);
    assert_eq!(output.references, expected);
}

/// The `AVAL` reader follows 64 levels below the root, so an import must not
/// bake a deeper value that would only fail when the asset loads.
#[test]
fn typed_data_nested_past_the_depth_limit_is_an_import_error() {
    // `[a.a...a]` with `tables` keys puts `x` at level `tables + 1`.
    let nested = |tables: usize| format!("type = \"Stats\"\n[{}]\nx = 1\n", ["a"; 64][..tables].join("."));

    let message = import_source(&nested(64))
        .expect_err("a value the reader would reject must not import")
        .to_string();
    assert!(
        message.contains("authored.acaciadata: value nesting exceeds the 64 level limit"),
        "{message}"
    );
    import_source(&nested(63)).expect("64 levels import");
}

/// The plan's `AbilityData` example as the importer bakes it: `type` keys pass
/// through for the C# read path to resolve. The C# suite loads these bytes
/// (`DataAssetTests.Load_TheImportedAbilityExampleBuildsItsReferences`).
#[test]
fn ability_example_bakes_the_shared_fixture() {
    const ABILITY: &str = r#"type = "AbilityData"
ability_name = "Toxic Detonation"
cooldown = { min = 1.0, max = 2.5 }

[[actions]]
type = "ApplyDamageAction"
damage_type = "Poison"
raw_damage = { input_type = "EffectStacks", multiplier = 3.0 }

[[actions]]
type = "CompareStatusAction"
op = "GreaterThan"
[actions.action_to_execute]
type = "ApplyHealAction"

[[on_hit]]
type = "Burn"
dps = 4.0
"#;
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("ability.acaciadata");
    fs::write(&source, ABILITY).unwrap();
    let context = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        source.to_string_lossy().to_string(),
        dir.path().join("cache").to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );
    let source = AcaciaDataSource::parse(context.source_path(), ABILITY).unwrap();
    let result = bake_typed_acaciadata(&context, source.type_name().unwrap(), source).expect("the example imports");
    assert_eq!(result.outputs[0].type_name, "AbilityData");
    let bytes = fs::read(&result.outputs[0].output_path).unwrap();

    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/serialization/aval/ability_data.rust.aval");
    if std::env::var("ACACIA_UPDATE_SERIALIZATION_FIXTURES").as_deref() == Ok("1") {
        fs::write(&fixture, &bytes).unwrap();
    }
    let expected = fs::read(&fixture).unwrap_or_else(|error| {
        panic!("missing fixture {}: {error}", fixture.display());
    });
    assert_eq!(expected, bytes, "ability_data.rust.aval no longer matches");
}
