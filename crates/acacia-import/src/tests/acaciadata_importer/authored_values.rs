use super::*;
#[cfg(feature = "acacia-animation3d")]
use glam::Quat;

fn import_source(contents: &str) -> Result<ImportResult, AssetRegistryError> {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("authored.acaciadata");
    fs::write(&source, contents).unwrap();
    let context = crate::test_support::execute_request(
        AssetId::new(),
        source.to_string_lossy().to_string(),
        dir.path().join("cache").to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );
    AcaciaDataImporter::default().execute(&context, &mut ())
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

    import_source("type = \"Stats\"\nspeed = 1.5\npoints = [1.0, 2]\n")
        .expect("finite numbers import");
}

/// The `AVAL` reader follows 64 levels below the root, so an import must not
/// bake a deeper value that would only fail when the asset loads.
#[test]
fn typed_data_nested_past_the_depth_limit_is_an_import_error() {
    // `[a.a...a]` with `tables` keys puts `x` at level `tables + 1`.
    let nested = |tables: usize| {
        format!(
            "type = \"Stats\"\n[{}]\nx = 1\n",
            ["a"; 64][..tables].join(".")
        )
    };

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
abilityName = "Toxic Detonation"
cooldown = { min = 1.0, max = 2.5 }

[[actions]]
type = "ApplyDamageAction"
damageType = "Poison"
rawDamage = { inputType = "EffectStacks", multiplier = 3.0 }

[[actions]]
type = "CompareStatusAction"
op = "GreaterThan"
[actions.actionToExecute]
type = "ApplyHealAction"

[[onHit]]
type = "Burn"
dps = 4.0
"#;
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("ability.acaciadata");
    fs::write(&source, ABILITY).unwrap();
    let context = crate::test_support::execute_request(
        AssetId::new(),
        source.to_string_lossy().to_string(),
        dir.path().join("cache").to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );
    let result = AcaciaDataImporter::default()
        .execute(&context, &mut ())
        .expect("the example imports");
    assert_eq!(result.outputs[0].type_name, "AbilityData");
    let bytes = fs::read(&result.outputs[0].output_path).unwrap();

    let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata/serialization/aval/ability_data.rust.aval");
    if std::env::var("ACACIA_UPDATE_SERIALIZATION_FIXTURES").as_deref() == Ok("1") {
        fs::write(&fixture, &bytes).unwrap();
    }
    let expected = fs::read(&fixture).unwrap_or_else(|error| {
        panic!("missing fixture {}: {error}", fixture.display());
    });
    assert_eq!(expected, bytes, "ability_data.rust.aval no longer matches");
}

#[cfg(feature = "acacia-animation3d")]
#[test]
fn rotations_are_normalised_and_a_degenerate_one_is_an_error() {
    let rotation = quat_from_array([0.0, 0.0, 0.0, 2.0], "rotation", "clip").unwrap();
    assert_eq!(rotation, Quat::IDENTITY);

    // The second one has finite parts whose squared length overflows.
    for parts in [[0.0; 4], [1e30, 0.0, 0.0, 0.0]] {
        let message = quat_from_array(parts, "rotation", "clip")
            .expect_err("a degenerate rotation must be rejected")
            .to_string();
        assert!(
            message.contains("rotation must be a non-zero quaternion with a finite length"),
            "{message}"
        );
    }
}
