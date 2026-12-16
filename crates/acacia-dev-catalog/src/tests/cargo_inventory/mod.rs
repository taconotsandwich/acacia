use super::*;
use crate::source_modules;

#[path = "live_module_cfg.rs"]
mod live_module_cfg;
#[path = "live_module_predicate.rs"]
mod live_module_predicate;
#[path = "live_source_cfg.rs"]
mod live_source_cfg;
#[path = "test_layout.rs"]
mod test_layout;

#[test]
fn manifest_bench_settings_apply_exact_defaults_and_overrides() {
    let settings = ManifestTargetSettings::parse(
        Path::new("fixture/Cargo.toml"),
        r#"
[lib]
bench = false
harness = false

[[bin]]
name = "disabled-bin"
bench = false
harness = false

[[example]]
name = "enabled-example"
bench = true
harness = false

[[test]]
name = "enabled-test"
bench = true
harness = false

[[bench]]
name = "disabled-bench"
bench = false
harness = false
"#,
    )
    .unwrap();

    for (kind, name, expected) in [
        (InventoryKind::Library, "fixture", false),
        (InventoryKind::Binary, "disabled-bin", false),
        (InventoryKind::Binary, "default-bin", true),
        (InventoryKind::IntegrationTest, "enabled-test", true),
        (InventoryKind::IntegrationTest, "default-test", false),
        (InventoryKind::CustomHarness, "enabled-test", true),
        (InventoryKind::Example, "enabled-example", true),
        (InventoryKind::Example, "default-example", false),
        (InventoryKind::Bench, "disabled-bench", false),
        (InventoryKind::Bench, "default-bench", true),
        (InventoryKind::CustomBuild, "build-script-build", false),
        (InventoryKind::Unsupported("future".to_owned()), "future", false),
    ] {
        assert_eq!(settings.benched_by_default(&kind, name), expected, "{kind:?}/{name}");
    }
    assert_eq!(
        settings.custom_test_harnesses,
        BTreeSet::from(["enabled-test".to_owned()])
    );
    for (kind, name, expected) in [
        (InventoryKind::Library, "fixture", false),
        (InventoryKind::Binary, "disabled-bin", false),
        (InventoryKind::Binary, "default-bin", true),
        (InventoryKind::IntegrationTest, "enabled-test", false),
        (InventoryKind::IntegrationTest, "default-test", true),
        (InventoryKind::CustomHarness, "enabled-test", false),
        (InventoryKind::Example, "enabled-example", false),
        (InventoryKind::Example, "default-example", true),
        (InventoryKind::Bench, "disabled-bench", false),
        (InventoryKind::Bench, "default-bench", true),
        (InventoryKind::CustomBuild, "build-script-build", false),
        (InventoryKind::Unsupported("future".to_owned()), "future", false),
    ] {
        assert_eq!(settings.uses_libtest_harness(&kind, name), expected, "{kind:?}/{name}");
    }
}

#[test]
fn malformed_and_duplicate_manifest_target_settings_fail_closed() {
    let lib_not_table = ManifestTargetSettings::parse(Path::new("lib/Cargo.toml"), "lib = true\n").unwrap_err();
    assert!(
        matches!(
            &lib_not_table,
            CargoInventoryError::InvalidManifest {
                source: ManifestTargetSettingError::LibNotTable,
                ..
            }
        ),
        "{lib_not_table:?}"
    );
    assert!(std::error::Error::source(&lib_not_table).is_some());

    let section_not_array =
        ManifestTargetSettings::parse(Path::new("section/Cargo.toml"), "[bin]\nname = \"tool\"\n").unwrap_err();
    assert!(
        matches!(
            &section_not_array,
            CargoInventoryError::InvalidManifest {
                source: ManifestTargetSettingError::SectionNotArray { section: "bin" },
                ..
            }
        ),
        "{section_not_array:?}"
    );

    let entry_not_table = ManifestTargetSettings::parse(Path::new("entry/Cargo.toml"), "bin = [1]\n").unwrap_err();
    assert!(
        matches!(
            &entry_not_table,
            CargoInventoryError::InvalidManifest {
                source: ManifestTargetSettingError::SectionEntryNotTable { section: "bin" },
                ..
            }
        ),
        "{entry_not_table:?}"
    );

    let missing_name =
        ManifestTargetSettings::parse(Path::new("missing/Cargo.toml"), "[[bin]]\nbench = false\n").unwrap_err();
    assert!(
        matches!(
            &missing_name,
            CargoInventoryError::InvalidManifest {
                source: ManifestTargetSettingError::MissingTargetName { section: "bin" },
                ..
            }
        ),
        "{missing_name:?}"
    );

    let invalid =
        ManifestTargetSettings::parse(Path::new("invalid/Cargo.toml"), "[lib]\nbench = \"yes\"\n").unwrap_err();
    assert!(
        matches!(
            &invalid,
            CargoInventoryError::InvalidManifest {
                source: ManifestTargetSettingError::NonBooleanSetting {
                    target: "[lib]",
                    key: "bench",
                },
                ..
            }
        ),
        "{invalid:?}"
    );

    let invalid_harness = ManifestTargetSettings::parse(
        Path::new("invalid-harness/Cargo.toml"),
        "[[bench]]\nname = \"benchmark\"\nharness = \"yes\"\n",
    )
    .unwrap_err();
    assert!(
        matches!(
            &invalid_harness,
            CargoInventoryError::InvalidManifest {
                source: ManifestTargetSettingError::NonBooleanSetting {
                    target: "[[bench]]",
                    key: "harness",
                },
                ..
            }
        ),
        "{invalid_harness:?}"
    );

    let duplicate = ManifestTargetSettings::parse(
        Path::new("duplicate/Cargo.toml"),
        r#"
[[bin]]
name = "duplicate"
bench = true

[[bin]]
name = "duplicate"
bench = false
"#,
    )
    .unwrap_err();
    assert!(
        matches!(
            &duplicate,
            CargoInventoryError::InvalidManifest {
                source: ManifestTargetSettingError::DuplicateBenchSetting { section: "bin", name },
                ..
            } if name == "duplicate"
        ),
        "{duplicate:?}"
    );

    let duplicate_harness = ManifestTargetSettings::parse(
        Path::new("duplicate-harness/Cargo.toml"),
        r#"
[[bench]]
name = "duplicate"
harness = true

[[bench]]
name = "duplicate"
harness = false
"#,
    )
    .unwrap_err();
    assert!(
        matches!(
            &duplicate_harness,
            CargoInventoryError::InvalidManifest {
                source: ManifestTargetSettingError::DuplicateHarnessSetting { section: "bench", name },
                ..
            } if name == "duplicate"
        ),
        "{duplicate_harness:?}"
    );
}
