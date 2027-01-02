# acacia-test

The project test model behind `acacia test`: the descriptor, command,
result and worker protocol types that runner, host and workers share, and,
with `native`, the SDK Rust project tests are written against, which a game
names as `acacia::testing`.

Package: none. Zone: runtime.

## Responsibilities

- Owns the wire types of a project test session: what a test is
  (`TestDescriptor`, `TestOptions`), what a worker is asked and answers
  (`TestSessionRequest`, `TestSessionResponse`, `WorkerRequestEnvelope`,
  `WorkerResponseEnvelope`), what a test asks its host to do
  (`TestCommand`), and how it ends (`TestResult`, `TestFailure`).
- Owns tolerances and comparisons a host applies to evidence:
  `compare_snapshot` with `SnapshotTolerance`, `ImageTolerance`,
  `InputRecording` validation, `MeasureOptions`/`MeasureBudget`/
  `Measurement` validation and window aggregation, and `fixture_aliases`,
  which names fixture nodes by name and by id.
- With `native`: the Rust test SDK (`ScriptTest`, `TestContext`, `Expect`,
  `Measure`, `TestInput`, `EventProbe`, UI handles), static registration
  and the driver script that runs the selected case inside a world.
- Spawns no process and owns no host; `acacia-test-runner` drives
  workers and `acacia-test-host` serves them.

## Layout

| Module | Responsibility |
|---|---|
| `descriptor` | `TestDescriptor`, `TestDescriptorError`, `TestOptions` (with defaults), `TestOptionsError`, `TestHost`, `TestPresentation`, `TestGpuAdapter`, `TestLanguage`, `SourceLocation` |
| `engine` | Host-side validation (`validate_test_options`, `validate_input_recording*`, `validate_*_tolerance`), `TestFailure` and `RecordedInput` wire accessors, `editor_route`, `observe_value`, `match_snapshot_value`, the GPU adapter a case runs on (`with_test_gpu_adapter`, `test_gpu_adapter`), and `TestValueSeal` |
| `session`, `worker` | Session requests and responses, `TestProgress`; the `ProjectTestWorker` trait, request and response envelopes, evidence transfer and its size limits |
| `command`, `ui` | `TestCommand` (capture, UI, snapshot, input and instance commands; `is_for_runner` tells those the runner carries out) and `UITestAction`; UI targets, windows, keys |
| `instance` | `TestInstanceSpec`, `TestInstanceRole` and `TestInstanceEvent`: a game a test starts beside its own, and what the runner tells the test about it |
| `allocator`, `result`, `observation`, `measure`, `recording` | `ProcessCountingAllocator` (including optional omission reason recorded by generated test entries) and `Heap`; `TestResult`, `TestStatus`, `FailureKind`, `TestFailure`, `TestLog`, `TestEvent`; `Observation`; `Measurement`, `MeasureOptions`, `MeasureBudget`, `MeasurementWindow` (window peak RSS growth and unmeasured-metric budget failure); `InputRecording`, `InputRecordingError` |
| `snapshot`, `image`, `aliases` | Snapshot comparison (`SnapshotToleranceError`), image tolerance (`ImageToleranceError`), fixture aliases |
| `native` | The `native` SDK: `ScriptTest`, `TestStep`, `TestFixture`, `TestValue`, `TEST_REGISTRATIONS` and `discover`; `context`, `driver`, `events`, `expect`, `faults`, `input`, `instances` (`TestInstance`), `measure`, `metadata` and `ui` |
| `src/script.rs` | The game-facing API, `acacia::testing`: options, hosts, context, expectations, probes, the attributes and `ScriptHarness` |
| `__private` (`src/lib.rs`) | What `#[acacia_test]` expands through (`TestRegistration`, `TEST_REGISTRATIONS`, `registration_descriptor`, `TestOptions`, `parameter`, `linkme`, `serde_json`); `native` only |

## Key types

- `TestDescriptor`: one discovered test, Rust or C#, with its id, source,
  options, covered contract names and case parameters. Hosts and the
  runner call `validate` on every descriptor they accept.
- `ProjectTestWorker`: what a worker process implements; one line of JSON
  per `WorkerRequestEnvelope`, answered by a `WorkerResponseEnvelope`
  with the same id. `TestSessionRequest::Start` carries the import worker an
  Editor case's project session starts, chosen by the host that runs the
  cases.
- `ScriptTest`: a Rust test case. `resume` returns
  `TestStep::WaitFrames`, `WaitFixedTicks`, `WaitInstance` or `Complete`,
  and the driver calls it again when the wait is over; `before_each` and
  `after_each` wrap the run.
- `TestInstance`: a game the test started with `TestContext::spawn_instance`,
  a process of its own. It holds the launch values and lines the runner
  delivered; `wait_launch_value` and `stop` queue a command for the runner
  and return the `TestStep` that waits for its answer.
- `NativeTestDriver` (`native::driver`): a `#[script]` with the largest
  execution order, so it runs after gameplay scripts each `Update` and
  `FixedUpdate`; it resumes the active case and collects its commands.

## Flow

A host calls `native::discover`, which builds every registration in
`TEST_REGISTRATIONS`, validates it and rejects duplicate ids. To run one,
the host calls `native::begin` with the id, the fixture aliases and the
options, adds the driver script by `NATIVE_TEST_DRIVER_NAME` to the
fixture, steps the world, reads progress with
`snapshot` and `drain_commands`, and ends with `cancel` or `clear`. The
active case is thread-local: one native test per engine thread.

## Invariants and decisions

1. `TestOptions` defaults are part of the contract: headless App host, no
   plan, 1/60 s frames, 600 frames, 30 s, 8 instances at one time. `validate` keeps deltas between
   0.00001 and 0.1 s and frame and time budgets above zero, and refuses a
   `plan` without its `instance` or the other way round, so discovery
   reports it.
2. Discovery never constructs a case; only the selected one is built, from
   `Default` plus its case parameters.
3. Evidence moves in chunks of `EVIDENCE_CHUNK_BYTES`, with per-file and
   per-transfer caps, so a device worker cannot flood the runner.
4. Unknown fields in `TestOptions`, tolerances and recordings are errors.
5. Large payloads in the protocol enums are boxed: `TestSessionRequest::Start`
   carries `Box<TestOptions>` and `TestSessionResponse::Finished` a
   `Box<TestResult>`, so no variant dwarfs its siblings or `WorkerRequest`
   on any host (a Windows `PathBuf` is 32 bytes). Boxing leaves the JSON
   unchanged.
6. `TestDescriptor::parameters` holds plain JSON values. JSON has no
   number for NaN or the infinities, so the C# host writes a non-finite
   case parameter as the string `NaN`, `Infinity` or `-Infinity`; the
   descriptor keeps it as that string.
7. A host carries out every `TestCommand` but those of `is_for_runner`,
   which it hands to the runner in `TestProgress::commands`. The runner
   answers with `TestSessionRequest::AdvanceInstances`, whose events reach
   the test before the frame it steps, and whose `paused_ms` is time the
   runner held the test, outside its limit. A test only sees an instance
   through those events: its name is free again once `Stopped` arrives.

## Dependencies

- `serde`, `serde_json`, `thiserror`, `uuid`. `native` adds `acacia-app`, `acacia-test-derive`,
  `acacia-script-rs`, `acacia-script-host` (with `test-harness`), `acacia-ecs` and `linkme`; `acacia-core` for `WindowId`.
- Dependents: `acacia` (`test-harness`), `acacia-test-runner`, `acacia-test-host`,
  `acacia-target-device-runner`, `acacia-cli`, `acacia-editor-runtime`,
  `acacia-input-editor`, `acacia-rendering3d-editor`, and generated
  test players and Play test images through `acacia-build` and `acacia-project`.

## Features

- `native`: the Rust test SDK, the `#[acacia_test]`, `#[before_each]`
  and `#[after_each]` macros and `ScriptHarness`. Off for the runner side,
  which only needs the protocol.

## Testing

- `src/tests/`: protocol round trips (`protocol_tests`), snapshot,
  recording, image and alias tests, and `src/tests/native/`, which runs cases in
  a world (attributes, waits, input, UI, events, failures, recordings, instances).
- Steps: `fast.test-framework-native-sdk` and
  `fast.test-framework-native-sdk-docs`. The C# side of the model,
  `Acacia.Testing`, is `fast.dotnet-testing-tests`.

## Entry points

- `native::discover`, `begin`, `snapshot`, `drain_commands`, `cancel`,
  `clear`, `install_editor_host`: the hooks a test host calls.
- `script`, which the facade exports as `acacia::testing`: test options, hosts, context, expectations, probes, test
  attributes and `ScriptHarness`.
