# acacia-acceptance

The Gherkin acceptance harness: the reviewed scenario corpus, the cucumber
runner that plays one execution partition of it, the evidence it publishes
and qualifies through `acacia-validation`, and the integration tests that
span packages no single crate reaches.

Package: none. Zone: dev.

## Responsibilities

- Owns the feature contract: scenario tags, metadata and step definitions
  of `tests/features`, and the checked-in `ScenarioCatalog` each scenario
  must match.
- Runs the approved scenarios of one `ExecutionTarget` through adapters
  (runtime play, CLI, cargo and import processes, editor sessions, GPU
  readback, loopback, .NET and platform builds) and their oracles.
- Writes one automated evidence document per partition, and qualifies a
  partition, the complete host catalog and the corpus summary from it.
- Hosts cross-package integration tests and the render pass benchmark.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `AcceptanceWorld`, the default feature, fixture and sample paths |
| `contract` | `load_features`, `validate_feature_suite`, `review_feature_corpus`; `ScenarioMetadata`, `AcceptanceEnvironment`, `AutomationMode`, `PlatformTarget`, `ScenarioAdapter`, the tag schema and step definitions |
| `src/contract/catalog.rs`, `src/contract/catalog/` | `ScenarioCatalog`, `checked_in_scenario_catalog` (`src/contract/catalog/checked_in/`), `ReviewedFeatureCorpus` and its digest, evidence authority |
| `src/contract/execution.rs`, `src/contract/execution/` | `ExecutionPartition`, `ExecutionTarget`, runner capabilities, host capability probes and the `CapabilityExecutionPlan` |
| `feature_identity`, `fixture` | `FeatureCorpusSnapshot`; `resolve_scenario_fixtures`, `FixtureIdentity` and isolated fixture workspaces |
| `scenario` | `ScenarioScope`, the adapters (`src/scenario/adapters/`), oracles, child-process registry and containment, and one reviewed driver per scenario family |
| `evidence` | `ScenarioEvidenceCollector`, `AutomatedEvidenceReport`, `AutomatedEvidenceEnvelope`, observations, negative controls, manual evidence, `EVIDENCE_ENV`, `FINAL_MARKER` |
| `qualification` | `qualify_acceptance_report`, `AcceptanceQualification`, `AcceptanceRunAuthoritySeed`, published evidence and the acceptance catalog digest |
| `partition_check`, `catalog_check`, `summary` | The binary's `partition`, `catalog` and `summary` commands |
| `bounded_file`, `bounded_wasm`, `executable_artifact`, `dotnet_tooling` | Bounded no-follow reads, core wasm preflight, captured tool executables, the .NET tooling the gate runs against |
| `linked_packages` | `LINKED_PACKAGES` and the package editors registered with the editor registry, generated from the package catalog |
| `build.rs` | Retains the cargo and rustc paths and identities, cargo home and target root; exports the `acacia_*` symbols on Linux and Windows |

Test-side files: `tests/acceptance.rs` with `tests/acceptance/` and
`tests/steps/` (the runner and step definitions), `tests/features/`,
`tests/fixtures/`, `tests/integration/`, `tests/tween_camera_allocations.rs`
and `benches/`.

## Key types

- `AcceptanceWorld`: the cucumber world of one scenario: its
  `ScenarioScope` (plan, evidence draft, adapters, child processes), the
  world document and its read-back snapshot, the frame and the reviewed
  drivers.
- `ScenarioMetadata`: a scenario's requirement, criticality, oracle class
  and independence, automation, clock and randomness control,
  environment, platform target, adapters and capabilities.
- `ReviewedFeatureCorpus`: the feature corpus reviewed against the
  checked-in catalog and bound by its digest.
- `ExecutionPartition`: the approved scenario executions of one target.
- `AcceptanceQualification`: the target, the acceptance
  `ValidationCatalog`, the `EvidenceBundle` and its `CatalogAssessment`.

## Flow

1. The `acceptance` runner captures the corpus, validates it against the
   step definitions and reviews it against the checked-in catalog.
2. It builds the partition named by `ACACIA_ACCEPTANCE_AUTOMATION`,
   `ACACIA_ACCEPTANCE_ENVIRONMENT` and `ACACIA_ACCEPTANCE_TARGET`, probes
   host capabilities, plans the capability environment, resolves fixtures
   and captures the run authority.
3. It materializes the reviewed corpus for execution and runs the
   scenarios of the partition; each scenario installs its plan in the
   world's scope before and completes its evidence after.
4. The collector finishes the report, fixture revalidation is recorded,
   and the qualified report is published to the path in `EVIDENCE_ENV`;
   the process exits non-zero unless the partition passed.
5. The verify step then runs `partition` on that document, and
   `acceptance.host-catalog` runs `catalog` over the headless, network,
   editor, gpu, managed, android-arm64 and web-wasm32 documents.

## Invariants and decisions

1. Only scenarios whose catalog entry is `Approved` enter a partition.
2. The runner executes the bytes it reviewed: the materialized corpus
   must have the reviewed digest, or the run stops.
3. Scenarios run one at a time on one thread through
   `futures::executor::block_on`, because the world owns a runtime play
   backend that is not `Send`.
4. A catalog is nonempty and its scenario, evidence, oracle,
   negative-control and mutation ids are unique.
5. `partition` accepts only a document for the named target that reports
   success and qualifies against the live repository.
6. `catalog` takes exactly its seven ordered partition documents, each a
   regular file of at most 16 MiB that does not change while it is read.
7. The library builds only with `harness`, so a test that spans two
   packages links neither the harness nor the packages it drives.
8. A platform build runs the executables its toolchain probe retained,
   identity-checked before each child. The Web toolchain needs the `clang`
   first on PATH, which its lease hands cc-rs as `CC_wasm32_unknown_unknown`.
9. A role executable (`RequiredExecutableArtifact`) is read under
   `MAX_SHIPPED_EXECUTABLE_BYTES`, its shipped shape, and staged into an
   `acacia-paths` `Bundle::prefix` layout (`bin/` and `lib/` via
   `native_libs_dir`, copying non-OS ELF `DT_NEEDED` shared libraries from
   the source bundle or `LD_LIBRARY_PATH` native prefixes); a host or
   toolchain program a lease retains (`ExecutableFileIdentity`), whose
   release sets its size, is read under `MAX_TOOLCHAIN_EXECUTABLE_BYTES`.

## Dependencies

- `acacia-validation` (catalogs, evidence bundles, assessment),
  `acacia-process-supervisor` (containment), `acacia-editor-protocol` and
  the package editors, `acacia-script-rs`, `acacia-script-cs`,
  `acacia-acceptance-native-script-probe`; with `harness`, `acacia-build`
  and `acacia-import-cli`; with `facade`, `acacia`; the engine package
  crates behind their package features; `cucumber`, `futures`,
  `wasmparser`, `goblin`.
- Dependents: none.

## Features

- `harness`: the library, the binary and the `acceptance` runner, with
  the packages the scenarios link.
- `facade`: the `acacia` facade for tests that install packages through
  it, with authoring builds of the packages it serializes.
- `default`: `harness`, `facade` and the engine package features, whose
  entries `just packages sync --write` generates.
- `gpu-timings`: the `render_pass_costs` benchmark.
- `import-worker-fixtures`, `shell-overlays`, `shell-panels`,
  `world-view-tests` and its per-package variants, `project-tests`,
  `package-parity`, `inspection-test-support`: gate integration modules
  that drive a live editor host, package editors or projects.

## Testing

- `src/tests/`: bounded reads and wasm, the catalog and partition checks,
  contract, evidence, executable artifacts, feature identity, fixtures,
  qualification, scenario and summary.
- `tests/integration/`: `feature_contract` and the cross-package modules.
- Steps: `breadth.acacia-acceptance` (default features with the editor
  host and world view test features) and `breadth.acacia-acceptance.metal`
  (one ignored shader library test by exact name).
- `.config/just/verify/acceptance.just`: `acceptance.feature-contract`,
  one automated scenarios step per partition (headless, network, editor,
  gpu, managed, and the android-arm64, web-wasm32, windows, ios and
  android platforms) and `acceptance.host-catalog`.
- Steps that run integration modules or tests by exact name: the
  animation, behavior, coreclr, editor, gpu, gpu-software, input, replay,
  tilemap and ui-doc families in `.config/just/verify/`, and
  `formal.acceptance-summary`, `formal.reachability.render-pass-costs`
  and `formal.reachability.benchmark-workloads`.

## Entry points

- The `acacia-acceptance` binary: `partition`, `catalog`, `summary`.
- The `acceptance` test target, a custom cucumber main.
- Library: `AcceptanceWorld`, `checked_in_scenario_catalog`,
  `qualify_acceptance_report`, `acceptance_summary`.
