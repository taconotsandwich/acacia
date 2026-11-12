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
