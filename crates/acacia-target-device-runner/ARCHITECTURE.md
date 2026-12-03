# acacia-target-device-runner

A one-shot binary that runs the target-runtime probe case from a packaged
Android or iOS simulator build on a leased device and writes what ran, for
the platform-runtime acceptance scenarios.

Package: none. Zone: dev.

## Responsibilities

- Reads one `TargetRuntimeRequest`, launches the probe case through
  `acacia-test-runner`'s `run_image_case`, and writes one
  `TargetRuntimeResult`, both defined in `acacia-validation`'s
  `target_runtime`.
- Reports the identity (name, length, `EvidenceDigest`) of the package and
  executable it actually handed to the device, so the acceptance side can
  bind its evidence to the bytes that ran.
- Never links `acacia-build`: it takes `acacia-test-runner` without its
  default `build` feature and `acacia-test` without `native`.

## Layout

| Module | Responsibility |
|---|---|
| `main` (`src/main.rs`) | Arguments, the bounded request read, claiming and writing the result file |
| `launch` | Opens the package, finds the executable, builds the probe `TestDescriptor`, runs the case and projects its world observation |

## Key types

- `TargetRuntimeRequest` and `TargetRuntimeResult`
  (`acacia_validation::target_runtime`): the request read and the result
  written; the result carries the launched `TargetRuntimeFileIdentity`
  of package and executable, the frame count and the
  `TargetRuntimeWorldProjection`.
- `TestImage` with `PROBE_BUNDLE_ID`: the device image handed to
  `run_image_case`, with no executable path of its own.

## Flow

`acacia-target-device-runner --request <path> --result <path>` reads at
most `REQUEST_LIMIT` bytes and validates the request, then claims the
result path with `create_new`. `launch::run` creates
`target-runtime-runner` beside the result, reads the executable from the
APK's lib/arm64-v8a entry or from the one `.app` that `ditto` extracts
from the iOS package, and runs `PROBE_TEST_ID` in a `TestImage` with
`PROBE_BUNDLE_ID` for `CONTROLLED_FRAME_COUNT` frames at the requested
timestep (Player host, headless). The single `target-runtime-world`
observation becomes the result's `TargetRuntimeWorldProjection`.

## Invariants and decisions

1. Exit status 2 means misuse only (bad arguments, request or result
   path). Once the result path is claimed, every launch failure is a
   `launch_error` in a well-formed result, so the acceptance step always
   has evidence to judge.
2. A launch error keeps only its first `LAUNCH_ERROR_LIMIT` bytes plus a
   count of what was dropped, so the result stays within `RESULT_LIMIT`.
3. On Android only the APK's arm64 library copy counts as the executable:
   packaging may strip other copies.
4. The result echoes the request; a launched identity stays empty until
   the runner has read the bytes it hands over.

## Dependencies

- `acacia-test` (descriptor types), `acacia-test-runner` (`TestImage`,
  `TestTarget`, `run_image_case`), `acacia-validation` (`target_runtime`,
  `EvidenceDigest`); `zip`, `serde_json`. Dev: `acacia-process-supervisor`,
  `tempfile`.
- No dependents. `acacia-dev-fixtures` builds it (its `fixture`
  command) and `acacia-acceptance` runs it through
  `ACACIA_ACCEPTANCE_TARGET_DEVICE_RUNNER_PATH`.

## Testing

- `src/tests/launch/mod.rs`: executable lookup in an APK and an extracted
  app, the probe descriptor, error bounding.
- `tests/integration/main.rs` runs the binary: misuse writes no result; an
  unsupported target and a failed install (the fake `adb` from
  `crates/acacia-test-runner/src/device/fixtures/adb.sh`) become results
  with a launch error.
- Steps: `breadth.acacia-target-device-runner`;
  `acceptance.fixture-target-device-runner` builds it for
  `acceptance.automated-platform-ios-scenarios` and
  `acceptance.automated-platform-android-scenarios`.

## Entry points

- The `acacia-target-device-runner` binary.
