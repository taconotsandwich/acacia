use acacia_asset::{ImportStage, ImporterMetadata};

use acacia_import_core::ImporterRegistry;

mod actions;
mod basic;
mod dependencies;
mod editor;
mod progress;
mod stale_format;
mod supervisor;

pub(crate) const PACKAGE_MULTI_OUTPUT: &str = "acacia-test-import-multi-output";
pub(crate) const PACKAGE_SHRINKING_OUTPUT: &str = "acacia-test-import-shrinking-output";
pub(crate) const PACKAGE_STUB_TEXTURE: &str = "acacia-test-import-stub-texture";
pub(crate) const PACKAGE_CONFLICTING_TEXT: &str = "acacia-test-import-conflicting-text";
pub(crate) const PACKAGE_PATH_DEPENDENT: &str = "acacia-test-import-path-dependent";
pub(crate) const PACKAGE_SIDECAR_AWARE: &str = "acacia-test-import-sidecar-aware";
pub(crate) const PACKAGE_MUTATING_INPUT: &str = "acacia-test-import-mutating-input";
pub(crate) const PACKAGE_SKIP_RACE: &str = "acacia-test-import-skip-race";
pub(crate) const PACKAGE_FAILING_AFTER_WRITE: &str = "acacia-test-import-failing-after-write";
pub(crate) const PACKAGE_CROSS_TARGET_OUTPUT: &str = "acacia-test-import-cross-target-output";
pub(crate) const PACKAGE_HANDOVER_FIRST: &str = "acacia-test-import-handover-first";
pub(crate) const PACKAGE_HANDOVER_SECOND: &str = "acacia-test-import-handover-second";
pub(crate) const PACKAGE_EXTENSION_SWITCHING: &str = "acacia-test-import-extension-switching";
pub(crate) const PACKAGE_AGGREGATE_ORDER: &str = "acacia-test-import-aggregate-order";
pub(crate) const PACKAGE_DEPENDENCY_CHAIN: &str = "acacia-test-import-dependency-chain";
pub(crate) const PACKAGE_DEPENDENCY_CYCLE: &str = "acacia-test-import-dependency-cycle";
pub(crate) const PACKAGE_SETTINGS_PROBE: &str = "acacia-test-import-settings-probe";
pub(crate) const PACKAGE_EDITOR_DEPENDENCY: &str = "acacia-test-import-editor-dependency";
pub(crate) const PACKAGE_EDITOR_LIFECYCLE: &str = "acacia-test-import-editor-lifecycle";
pub(crate) const PACKAGE_SELECTION_GRAPH: &str = "acacia-test-import-selection-graph";
pub(crate) const PACKAGE_SUPERVISOR_PROBE: &str = "acacia-test-import-supervisor-probe";
pub(crate) const PACKAGE_PROGRESS_REPORTING: &str = "acacia-test-import-progress-reporting";
pub(crate) const PACKAGE_STALE_FORMAT: &str = "acacia-test-import-stale-format";

pub(crate) fn is_fixture_package(package: &str) -> bool {
    matches!(
        package,
        PACKAGE_MULTI_OUTPUT
            | PACKAGE_SHRINKING_OUTPUT
            | PACKAGE_STUB_TEXTURE
            | PACKAGE_CONFLICTING_TEXT
            | PACKAGE_PATH_DEPENDENT
            | PACKAGE_SIDECAR_AWARE
            | PACKAGE_MUTATING_INPUT
            | PACKAGE_SKIP_RACE
            | PACKAGE_FAILING_AFTER_WRITE
            | PACKAGE_CROSS_TARGET_OUTPUT
            | PACKAGE_HANDOVER_FIRST
            | PACKAGE_HANDOVER_SECOND
            | PACKAGE_EXTENSION_SWITCHING
            | PACKAGE_AGGREGATE_ORDER
            | PACKAGE_DEPENDENCY_CHAIN
            | PACKAGE_DEPENDENCY_CYCLE
            | PACKAGE_SETTINGS_PROBE
            | PACKAGE_EDITOR_DEPENDENCY
            | PACKAGE_EDITOR_LIFECYCLE
            | PACKAGE_SELECTION_GRAPH
            | PACKAGE_SUPERVISOR_PROBE
            | PACKAGE_PROGRESS_REPORTING
            | PACKAGE_STALE_FORMAT
    )
}

#[cfg(test)]
pub(crate) fn settings_probe_schema() -> acacia_asset::ImporterSettingsSchema {
    actions::settings_probe_schema()
}

pub(super) fn register_enabled_importers(registry: &mut impl ImporterRegistry, package_enabled: impl Fn(&str) -> bool) {
    if package_enabled(PACKAGE_MULTI_OUTPUT) {
        registry.register_builtin(basic::MultiOutputImporter);
    }
    if package_enabled(PACKAGE_SHRINKING_OUTPUT) {
        registry.register_builtin(basic::ShrinkingOutputImporter);
    }
    if package_enabled(PACKAGE_STUB_TEXTURE) {
        registry.register_builtin(basic::StubTextureImporter);
    }
    if package_enabled(PACKAGE_CONFLICTING_TEXT) {
        registry.register_builtin(basic::ConflictingTextImporter);
    }
    if package_enabled(PACKAGE_PATH_DEPENDENT) {
        registry.register_builtin(basic::PathDependentImporter);
    }
    if package_enabled(PACKAGE_SIDECAR_AWARE) {
        registry.register_builtin(basic::SidecarAwareImporter);
    }
    if package_enabled(PACKAGE_MUTATING_INPUT) {
        registry.register_builtin(actions::MutatingInputImporter);
    }
    if package_enabled(PACKAGE_SKIP_RACE) {
        registry.register_builtin(actions::SkipRaceImporter::new());
    }
    if package_enabled(PACKAGE_FAILING_AFTER_WRITE) {
        registry.register_builtin(basic::FailingAfterWriteImporter);
    }
    if package_enabled(PACKAGE_CROSS_TARGET_OUTPUT) {
        registry.register_builtin(actions::CrossTargetOutputImporter);
    }
    if package_enabled(PACKAGE_HANDOVER_FIRST) {
        registry.register_builtin(actions::HandoverImporter::first());
    }
    if package_enabled(PACKAGE_HANDOVER_SECOND) {
        registry.register_builtin(actions::HandoverImporter::second());
    }
    if package_enabled(PACKAGE_EXTENSION_SWITCHING) {
        registry.register_builtin(basic::ExtensionSwitchingImporter);
    }
    if package_enabled(PACKAGE_AGGREGATE_ORDER) {
        registry.register_builtin(dependencies::AggregateOrderImporter::new());
    }
    if package_enabled(PACKAGE_DEPENDENCY_CHAIN) {
        registry.register_builtin(dependencies::DependencyChainImporter::new());
    }
    if package_enabled(PACKAGE_DEPENDENCY_CYCLE) {
        registry.register_builtin(dependencies::DependencyCycleImporter::new());
    }
    if package_enabled(PACKAGE_SETTINGS_PROBE) {
        registry.register_builtin(actions::SettingsProbeImporter::new());
    }
    if package_enabled(PACKAGE_EDITOR_DEPENDENCY) {
        registry.register_builtin(editor::EditorDependencyImporter);
    }
    if package_enabled(PACKAGE_EDITOR_LIFECYCLE) {
        registry.register_builtin(editor::EditorLifecycleImporter);
    }
    if package_enabled(PACKAGE_SELECTION_GRAPH) {
        registry.register_builtin(editor::SelectionClaimOwnerImporter);
        registry.register_builtin(editor::SelectionOrdinaryConsumerImporter);
    }
    if package_enabled(PACKAGE_SUPERVISOR_PROBE) {
        registry.register_builtin(supervisor::SupervisorProbeImporter);
    }
    if package_enabled(PACKAGE_PROGRESS_REPORTING) {
        registry.register_builtin(progress::ProgressReportingImporter);
    }
    if package_enabled(PACKAGE_STALE_FORMAT) {
        registry.register_builtin(stale_format::StaleFormatImporter);
    }
}

fn source_metadata(id: &'static str, package: &'static str, extensions: &'static [&'static str]) -> ImporterMetadata {
    ImporterMetadata::new(id, "v1", package, extensions.iter().copied(), ImportStage::Source)
}
