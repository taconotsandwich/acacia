# acacia-validation

The validation contract model: a catalog of requirements with oracles,
evidence definitions and negative controls, the evidence bundles a run
produces against it, and the gates that judge one against the other.

Package: none. Zone: tooling.

## Responsibilities

- Owns the catalog types and their validation, the canonical encoding
  and digest a catalog is bound by, evidence bundles and their merge,
  per-requirement assessment, the completeness ratchet, domain shards,
  the projection of a catalog onto verifier steps, and the
  target-runtime request and result files.
- Pure data and rules: reads no workspace, runs no verifier step and
  spawns no process. `acacia-dev-formal` builds catalogs and inventories
  from the repository; this crate judges them.

## Layout

| Module | Responsibility |
|---|---|
| `id`, `model` | Checked ids (`RequirementId`, `OracleId`, `EvidenceDefinitionId`, `NegativeControlId`, `MutationId`); `Requirement`, `Oracle`, `RequiredEvidence`, `NegativeControl`, `CatalogCompleteness`, `ValidationOutcome` |
| `catalog`, `catalog_digest` | `ValidationCatalog::validate` and its `CatalogIssue`s; `canonical_bytes`, `digest`, `encode_json`, `parse_json` |
| `domain_shard` | `ValidationDomainShard`, Gherkin scenario bindings, `merge_domain_shards` into one catalog |
| `evidence`, `evidence_bundle`, `evidence_digest`, `evidence_error`, `evidence_target`, `evidence_validation`, `provenance` | `RunIdentity`, `EvidenceMapping`, `EvidenceArtifact`, `EvidenceBundle` and `EvidenceBundleSet`, `EvidenceDigest`, `TargetCardinality`; repository, tool and catalog provenance of a run |
| `mutation` | `MutationEvidence`, `MutationSource`, `ControlStimulus`: what a negative control mutated and whether it was detected |
| `assessment` | `ValidationCatalog::assess`, `CatalogAssessment`, `RequirementAssessment` |
| `completeness` | `CompletenessInventory`, `CompletenessRatchet::diagnose` (`src/completeness/diagnose.rs`), `CompletenessReport` and its findings |
| `projection` | `CatalogProjection::build`: binds evidence definitions to verifier steps and actions, with `ProjectionCacheRecord`s |
| `acceptance_summary`, `target_runtime` | `AcceptanceSummary` of the acceptance corpus; the target-device request and result protocol (`TargetRuntimeRequest`, `TargetRuntimeResult`, limits, probe ids) |
| `src/bin/` | The `validation` CLI: `check-structure`, `run`, `merge` |

## Key types

- `ValidationCatalog`: scope, `CatalogCompleteness` (complete against a
  requirement inventory, or partial with rationale and omitted scopes)
  and the `Requirement`s, each with sources, oracles, required evidence
  and negative controls.
- `EvidenceBundle`: one run's `RunIdentity` (with provenance naming the
  catalog digest) and its `EvidenceMapping`s, each naming a requirement,
  evidence definition, oracle and environment with an outcome, an
  observation and negative-control evidence.
- `CatalogAssessment`: one `RequirementAssessment` per requirement, an
  outcome and its explanation.
- `CompletenessInventory`: the workspace subjects, coverage mappings,
  configuration reachability, evidence registrations and exclusions one
  catalog digest is ratcheted against.

## Flow

`validation check-structure` loads a catalog and an inventory, requires
the inventory's catalog digest to match, and reports the ratchet's
findings. `validation run` also loads a bundle, requires its environment
to be the requested scope, calls `assess`, and passes only when every
requirement passed. `validation merge` combines bundles into a set in
`development` or `release` mode. Each prints one JSON verdict; exit 0
is a pass or a report-only run, 1 a failed gate, 2 an input error.

## Invariants and decisions

1. Catalogs, requirements and target-runtime files are strict: unknown
   JSON fields are errors, and target-runtime requests and results both
   check `PROTOCOL_VERSION`. A catalog parses only from its canonical
   encoding, so its SHA-256 digest is the identity evidence binds to.
2. Evidence for another catalog digest is refused, not judged.
3. A requirement passes only on digest-validated evidence for every
   required evidence and environment boundary, through its declared
   oracle; unknown definitions, replays and unknown requirements make it
   `Disputed` or failed, and missing evidence is `NotRun`.
4. A critical requirement needs an independent, qualified oracle and a
   negative control; each control must be evidenced once, by its own
   oracle and mutation, and detected.
5. Release merges refuse evidence from a dirty repository.
6. Every requirement with required evidence must be bound to a verifier
   step before a projection builds.

## Dependencies

- `serde`, `serde_json`, `sha2`, `clap`; no workspace crates.
- Dependents: `acacia-dev-formal`, `acacia-acceptance`,
  `acacia-test-runner` (contract coverage), `acacia-target-device-runner`
  and `acacia-dev-fixtures` (target-runtime protocol).

## Testing

- `src/tests/`: catalog policy, model, evidence and bundles, negative
  controls, mutation, projection, completeness, domain shards,
  acceptance summary and the CLI's argument parsing and catalog binding
  (`src/tests/validation_cli/`).
- `tests/integration/main.rs`: black-box execution of the `validation` binary entry point.
- Steps: `breadth.acacia-validation`; `formal.structure-gate` runs
  `validation check-structure` on the catalog `acacia-dev-formal`
  materializes.

## Entry points

- The `validation` binary (`src/bin/validation.rs`).
- Library: `ValidationCatalog::validate`, `assess`, `digest`,
  `merge_domain_shards`, `CompletenessRatchet::diagnose`,
  `CatalogProjection::build`, `EvidenceBundle::parse_json`.
