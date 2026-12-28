# acacia-gpu-test-support

The GPU probe tests share: it opens a test device once, decides whether a
test runs, skips or fails without one, and releases cached devices at
process exit.

Package: `acacia-rendering`. Zone: tooling.

## Responsibilities

- Re-exports the probe vocabulary `acacia-gpu` owns in its hidden
  `test_helpers` module (`GpuRequirement`, `GpuProbeFailure`,
  `classify_probe`, `gpu_test_graphics_config`, ...), so the parsers and
  rules live in one place, and its `CompilerBlock`.
- Adds `GpuTestHarness` for crates that probe with their own closure, and
  helpers that resolve a single probe or GPU action.
- Holds no rendering and no test cases for other crates.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `GpuTestHarness`, `linked_gpu`, `gpu_or_skip`, `gpu_action_or_skip`, `play_project_on_linked_gpu`, the re-exports |

## Key types

- `GpuTestHarness`: a `static` per test binary. `get_or_probe` runs the
  caller's probe once, checks the adapter with `validate_gpu_test_adapter`,
  turns on `with_pipeline_waiting`, prints one evidence line and hands out
  clones of one master device.

## Invariants and decisions

1. `ACACIA_REQUIRE_GPU` decides what a failed probe means: unset or `0`
   skips, `1` panics, any other value panics while parsing. A successful
   probe always runs.
2. Test devices wait for pipelines, so results never depend on the
   background compiler's timing. A test of the pending state takes a
   `CompilerBlock` and a device clone that does not wait.
3. Every probe prints a `GpuFacts` or `GpuProbeFailure` evidence line to
   stderr, so a skipped test says why.
4. Each harness's master device is dropped by the process-exit hook of
   `register_exit_teardown`, which `acacia-gpu` re-arms after each test
   thread so cached devices go before backend exit handlers. Poisoned
   locks are recovered, so a panicking test cannot strand a device. With
   `ACACIA_PIPELINE_PROFILE` set, teardown prints the pipeline statistics.
5. `play_project_on_linked_gpu` writes `[graphics] software_adapter` into
   a project's `<name>.acaprj` manifest (resolved through
   `acacia_project::manifest::find_project_manifest`) to match the adapter class
   of `linked_gpu`, because Play mode and Players read that setting, not
   `ACACIA_GPU_TEST_ADAPTER`.

## Dependencies

- `acacia-gpu` for `test_helpers` and `GpuDevice`, `acacia-rhi` for
  `DeviceClass`, `acacia-core`, `acacia-project`; external `toml`.
- Dependents: dev-dependency of rendering and `-shader-aot` crates and
  of `acacia-ui-editor`;
  optional dependency of `acacia-cli` and `acacia-test-runner` (their
  `acacia-rendering` feature), of `acacia-editor-host` and
  `acacia-rendering-editor` (`test-support`);
  a normal dependency of `acacia-shader-test-support`.

## Testing

- `src/tests/lib/mod.rs`: shared parsers, skip, run and fail per failure
  class, evidence lines and exit teardown. No test touches a GPU.
- `src/tests/lib/probe.rs`: `get_or_probe`, `gpu_or_skip` and
  `gpu_action_or_skip` on injected results, and `linked_gpu`,
  `linked_gpu_evidence` and `play_project_on_linked_gpu` on the real
  adapter. Each test holds with `ACACIA_REQUIRE_GPU` unset or `1`. It is
  a registered GPU test source of `acacia-dev-catalog`.
- Steps: `breadth.acacia-gpu-test-support`, which skips the `probe`
  tests, and `gpu.gpu-test-support-library`, which runs every library
  test with `ACACIA_REQUIRE_GPU=1` on any adapter.

## Entry points

- `GpuTestHarness::get_or_probe`, `linked_gpu`, `linked_gpu_evidence`,
  `gpu_or_skip`, `gpu_action_or_skip`, `report_gpu_facts`,
  `play_project_on_linked_gpu`.
