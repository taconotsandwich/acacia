use acacia_validation::{OracleClass, OracleIndependence, RequirementCriticality};

use super::{count, entry, text, world_units, ClockSpec, ScenarioSpec};
use crate::{AcceptanceEnvironment, ScenarioAdapter, ScenarioCapability};

const UNIX_EDITOR: &[ScenarioCapability] = &[ScenarioCapability::UnixEditorHost];
const UNIX_CONTAINED: &[ScenarioCapability] = &[
    ScenarioCapability::UnixEditorHost,
    ScenarioCapability::CompleteDescendantContainment,
];

pub(super) fn entries() -> Vec<super::ScenarioCatalogEntry> {
    vec![
        entry(ScenarioSpec {
            scenario: "editor-authoring-action-001",
            requirement: "editor.authoring.actions",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::StateTransition,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::None,
            environment: AcceptanceEnvironment::Editor,
            platform_target: None,
            adapters: &[ScenarioAdapter::EditorSession],
            capabilities: UNIX_EDITOR,
            observations: &[text(
                "authoring.case-map",
                "create-top-level-node=>Gameplay Root top-level 3D node, selection, dirty, history projection; select-camera=>selected Camera projection; rename-camera=>Gameplay Camera projection; disable-camera=>disabled Camera projection; enable-disabled-root=>enabled authored root projection",
            )],
            controls: &[],
        }),
        entry(ScenarioSpec {
            scenario: "editor-history-undo-redo-001",
            requirement: "editor.history.undo-redo",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::StateTransition,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::None,
            environment: AcceptanceEnvironment::Editor,
            platform_target: None,
            adapters: &[ScenarioAdapter::EditorSession],
            capabilities: UNIX_EDITOR,
            observations: &[
                text(
                    "history.transition-trace",
                    "renamed projection, exact initial projection after undo, exact renamed projection after redo",
                ),
                text(
                    "history.transaction-identity",
                    "undo and redo report the same nonempty transaction ID",
                ),
            ],
            controls: &[],
        }),
        entry(ScenarioSpec {
            scenario: "editor-save-reopen-001",
            requirement: "editor.session.save-reopen",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::RoundTrip,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::None,
            environment: AcceptanceEnvironment::Editor,
            platform_target: None,
            adapters: &[ScenarioAdapter::EditorSession],
            capabilities: UNIX_EDITOR,
            observations: &[
                text(
                    "saved-world.bytes",
                    "byte-identical to independently reviewed canonical Main Camera world bytes",
                ),
                text(
                    "reopened.semantic-projection",
                    "exact reviewed Main Camera projection",
                ),
                text("reopened.dirty-state", "clear"),
            ],
            controls: &[],
        }),
        entry(ScenarioSpec {
            scenario: "editor-ndjson-parity-001",
            requirement: "editor.session.ndjson-parity",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::ReferenceModel,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::None,
            environment: AcceptanceEnvironment::Editor,
            platform_target: None,
            adapters: &[
                ScenarioAdapter::EditorSession,
                ScenarioAdapter::EditorNdjsonProcess,
            ],
            capabilities: UNIX_CONTAINED,
            observations: &[
                text(
                    "direct.response-sequence",
                    "exact reviewed select Camera, rename Main Camera, enable disabled root responses",
                ),
                text(
                    "ndjson.response-sequence",
                    "exact reviewed select Camera, rename Main Camera, enable disabled root responses",
                ),
                text(
                    "direct.final-projection",
                    "exact reviewed edited project projection",
                ),
                text(
                    "ndjson.final-projection",
                    "exact reviewed edited project projection",
                ),
                text(
                    "route-parity",
                    "direct and NDJSON response sequences and final projections are identical",
                ),
            ],
            controls: &[],
        }),
        entry(ScenarioSpec {
            scenario: "editor-malformed-route-rollback-001",
            requirement: "editor.route.malformed-rollback",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::StateTransition,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::None,
            environment: AcceptanceEnvironment::Editor,
            platform_target: None,
            adapters: &[
                ScenarioAdapter::EditorSession,
                ScenarioAdapter::EditorNdjsonProcess,
            ],
            capabilities: UNIX_CONTAINED,
            observations: &[
                text(
                    "route.response",
                    "InvalidArguments naming the missing name argument",
                ),
                text(
                    "editor.projection-digests",
                    "world, selection, undo, redo, dirty-state, and disk projections equal their recorded pre-request values",
                ),
            ],
            controls: &[],
        }),
        entry(ScenarioSpec {
            scenario: "editor-hierarchy-multiple-roots-001",
            requirement: "editor.hierarchy.multiple-roots",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::StateTransition,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::None,
            environment: AcceptanceEnvironment::Editor,
            platform_target: None,
            adapters: &[ScenarioAdapter::EditorUi],
            capabilities: UNIX_CONTAINED,
            observations: &[
                count("hierarchy.root-count", 2),
                text("hierarchy.root-order", "Camera, World"),
                text(
                    "world.subtree-digest",
                    "equals the recorded original World subtree digest",
                ),
                text("selection.node-name", "Camera"),
            ],
            controls: &[],
        }),
        entry(ScenarioSpec {
            scenario: "editor-hierarchy-invalid-dimension-001",
            requirement: "editor.hierarchy.invalid-dimension",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::StateTransition,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::None,
            environment: AcceptanceEnvironment::Editor,
            platform_target: None,
            adapters: &[ScenarioAdapter::EditorUi],
            capabilities: UNIX_CONTAINED,
            observations: &[
                text(
                    "drop.error-class",
                    "typed dimension-validation error",
                ),
                text(
                    "editor-state.projection-digest",
                    "hierarchy, selection, undo, redo, and world equal their recorded pre-drop projection",
                ),
                text(
                    "ui.diagnostic",
                    "exact reviewed public mixed-dimension diagnostic",
                ),
            ],
            controls: &[],
        }),
        entry(ScenarioSpec {
            scenario: "import-supported-gltf-001",
            requirement: "editor.import.supported-gltf",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::ReferenceModel,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::None,
            environment: AcceptanceEnvironment::Editor,
            platform_target: None,
            adapters: &[ScenarioAdapter::ImportProcess],
            capabilities: UNIX_CONTAINED,
            observations: &[
                text(
                    "dependencies.source-paths-digests",
                    "exact hand-authored source dependency path and digest projection",
                ),
                text(
                    "dependencies.staged-paths-digests",
                    "exact hand-authored staged dependency path and digest projection",
                ),
                text(
                    "scene.projection",
                    "exact hand-authored hierarchy, mesh fields, material binding, and texture key",
                ),
                text(
                    "registry.dependency-graph",
                    "exact hand-authored registry dependency graph",
                ),
                text(
                    "objects.digests",
                    "every published object digest equals the hand-authored projection",
                ),
            ],
            controls: &[],
        }),
        entry(ScenarioSpec {
            scenario: "import-rejected-input-001",
            requirement: "editor.import.rejection",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::StateTransition,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::None,
            environment: AcceptanceEnvironment::Editor,
            platform_target: None,
            adapters: &[ScenarioAdapter::ImportProcess],
            capabilities: UNIX_CONTAINED,
            observations: &[
                text(
                    "failure.case-map",
                    "unsupported-extension=>Preparation/InvalidInput; malformed-gltf=>Analysis/ImporterRejected; missing-dependency=>Analysis/ImporterRejected",
                ),
                text(
                    "source-context.case-map",
                    "unsupported-extension=>no source key, asset ID, importer; malformed-gltf=>malformed source key, asset ID, gltf importer; missing-dependency=>source key, asset ID, gltf importer",
                ),
                count("publication.registry-count", 0),
                count("publication.manifest-count", 0),
                count("publication.object-count", 0),
                count("publication.imported-source-count", 0),
                count("publication.dependency-count", 0),
                count("publication.staging-count", 0),
            ],
            controls: &[],
        }),
        entry(ScenarioSpec {
            scenario: "import-settings-reimport-001",
            requirement: "editor.import.settings-reimport",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::StateTransition,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::None,
            environment: AcceptanceEnvironment::Editor,
            platform_target: None,
            adapters: &[ScenarioAdapter::ImportProcess],
            capabilities: UNIX_CONTAINED,
            observations: &[
                text(
                    "source-asset.id",
                    "equals the recorded pre-reimport source asset ID",
                ),
                world_units("terrain.tile-world-size", 8),
                text(
                    "action.digest",
                    "differs from the recorded tile_world_size=1 action digest",
                ),
                text(
                    "object.digest",
                    "differs from the recorded tile_world_size=1 object digest",
                ),
                count("stale-asset.count", 0),
            ],
            controls: &[],
        }),
        entry(ScenarioSpec {
            scenario: "import-noop-reimport-001",
            requirement: "editor.import.noop-reimport",
            criticality: RequirementCriticality::Required,
            oracle_class: OracleClass::Metamorphic,
            independence: OracleIndependence::IndependentlyDerived,
            clock: ClockSpec::None,
            environment: AcceptanceEnvironment::Editor,
            platform_target: None,
            adapters: &[ScenarioAdapter::ImportProcess],
            capabilities: UNIX_CONTAINED,
            observations: &[
                text("import.result", "Skipped"),
                text(
                    "generation.sha",
                    "equals the recorded pre-reimport generation SHA",
                ),
                text(
                    "project-import-head.bytes",
                    "byte-identical to the recorded pre-reimport HEAD bytes",
                ),
                count("changed-asset-id.count", 0),
                text(
                    "artifact.projection",
                    "every artifact identity, dependency, and object digest equals the recorded pre-reimport projection",
                ),
                count("stale-asset.count", 0),
            ],
            controls: &[],
        }),
    ]
}
