use super::*;
use std::fs;
use std::path::PathBuf;

use crate::worker::test_importers;

fn make_temp_dir() -> PathBuf {
    let id = acacia_core::AssetId::new();
    let dir = std::env::temp_dir()
        .join(format!("acacia-test-{id}"))
        .join("assets");
    fs::create_dir_all(&dir).expect("create temp dir");
    dir.canonicalize().expect("canonical temp dir")
}

trait WorkerFixture {
    fn package(&self) -> &'static str;
}

macro_rules! worker_fixture {
    ($fixture:ident, $package:ident) => {
        struct $fixture;

        impl WorkerFixture for $fixture {
            fn package(&self) -> &'static str {
                test_importers::$package
            }
        }
    };
}

worker_fixture!(MultiOutputImporter, PACKAGE_MULTI_OUTPUT);
worker_fixture!(ShrinkingOutputImporter, PACKAGE_SHRINKING_OUTPUT);
worker_fixture!(StubTextureImporter, PACKAGE_STUB_TEXTURE);
worker_fixture!(PathDependentImporter, PACKAGE_PATH_DEPENDENT);
worker_fixture!(SidecarAwareImporter, PACKAGE_SIDECAR_AWARE);
worker_fixture!(MutatingInputImporter, PACKAGE_MUTATING_INPUT);
worker_fixture!(SkipRaceImporter, PACKAGE_SKIP_RACE);
worker_fixture!(FailingAfterWriteImporter, PACKAGE_FAILING_AFTER_WRITE);
worker_fixture!(CrossTargetOutputImporter, PACKAGE_CROSS_TARGET_OUTPUT);
worker_fixture!(HandoverFirstImporter, PACKAGE_HANDOVER_FIRST);
worker_fixture!(HandoverSecondImporter, PACKAGE_HANDOVER_SECOND);
worker_fixture!(ExtensionSwitchingImporter, PACKAGE_EXTENSION_SWITCHING);
worker_fixture!(AggregateOrderImporter, PACKAGE_AGGREGATE_ORDER);
worker_fixture!(DependencyChainImporter, PACKAGE_DEPENDENCY_CHAIN);
worker_fixture!(DependencyCycleImporter, PACKAGE_DEPENDENCY_CYCLE);
worker_fixture!(SettingsProbeImporter, PACKAGE_SETTINGS_PROBE);
worker_fixture!(SupervisorProbeImporter, PACKAGE_SUPERVISOR_PROBE);
worker_fixture!(ProgressReportingImporter, PACKAGE_PROGRESS_REPORTING);

impl WorkerFixture for crate::CopyImporter {
    fn package(&self) -> &'static str {
        "acacia-core"
    }
}

#[cfg(any(feature = "acacia-animation3d", feature = "acacia-rendering2d"))]
impl WorkerFixture for crate::AcaciaDataImporter {
    fn package(&self) -> &'static str {
        "acacia-core"
    }
}

fn conflicting_text_catalog_entry() -> acacia_asset::ImporterCatalogEntry {
    acacia_asset::ImporterCatalogEntry::new(
        acacia_asset::ImporterDeclaration::new(
            acacia_asset::ImporterMetadata::new(
                "conflicting-text",
                "catalog-test",
                test_importers::PACKAGE_CONFLICTING_TEXT,
                ["TXT"],
                acacia_asset::ImportStage::Source,
            ),
            acacia_asset::ImporterSettingsSchema::empty(),
        )
        .expect("conflicting importer declaration"),
        acacia_asset::ImporterImplementation::BuiltIn,
        "acacia-test-engine",
    )
    .expect("conflicting catalog entry")
}
