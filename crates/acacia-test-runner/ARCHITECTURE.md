# acacia-test-runner

The host side of project tests: builds a project's test image, starts a
test worker from it on the desktop, in a browser or on a mobile device,
drives each case over the `acacia-test` worker protocol and writes the
run report.

Package: none. Zone: tooling.

## Responsibilities

- Owns discovery, selection, per-case worker sessions, cancellation, evidence retention, baseline
  upload, contract coverage and the JSON and JUnit reports.
- Builds images only through `acacia-build`, `acacia-import` and `acacia-project`, and the other
  games of a test's Play plan through `acacia-run` (feature `build`); without it a caller supplies
  its own builder, and a test that names a plan is refused.
- Holds no test protocol of its own: requests, responses, descriptors and failures are `acacia-test`
  types.

## Layout

| Module | Responsibility |
|---|---|
| `target`, `request` | `TestTarget`, `ParseTestTargetError`, `TestRuntime`, `ParseTestRuntimeError`, `TestSuite`, `TestBuildRequest`, `TestImage`; `TestRunRequest` and its selection (`matches`) |
| `nextest` | Exact-version `cargo-nextest` lookup (`tool`, `ACACIA_NEXTEST_PATH`), managed installation on a miss (`install`, version and digests from `.config/nextest.toml` and `.config/dev-tools.toml`), stable `cargo:<manifest>#<binary>#<case>` ids and JSON parsers (`protocol`), and Cargo script test discovery/execution with `--retries 0` and `--no-fail-fast` (`exec`, feature `build`) |
| `build`, `import_worker` | `project_image`: prepares editor imports, runs host `dev` `[build.native.<id>]` steps once per image, builds `ProjectTestImage::App` for discovery/`App` and `ProjectTestImage::Editor` for `Editor` reporting only the stages that run through `acacia_build::build::BuildProgress`, and builds the packaged Player image for `Player`, bundled into the `acacia_run::RunFolder` it is given, else into its product's `bundle` (for `acacia test build`, whose image outlives the command); `import_worker`: installed import worker lookup and `stage_import_worker` |
| `plan` | The plans a test can name: `check_test` refuses a test that cannot run beside its plan, `ProjectPlans` (`src/plan/project.rs`, feature `build`) runs those of `<name>.acaprj` through `acacia-run`, and builds and starts the one game a `TestInstanceSpec` describes (`build_instance`) |
| `runner` | `TestRunner`: discovery, `run` (`src/runner/execution.rs`), one case per worker (`src/runner/case.rs`), the games beside it (`src/runner/games.rs`), those the test starts itself (`src/runner/instances.rs`) and how long it waits for one (`src/runner/phase.rs`), `run_image_case` for prebuilt device images |
| `worker` | `WorkerClient`: the line channel to one worker and the lease (native process, browser or device) it runs under |
| `browser` | `BrowserLease`: the `HeadlessBrowser` of `acacia-web-bundle-server` on the web bundle, which `BrowserServer` serves; its routes under `/__acacia_test/` are the bridge between the worker's socket and the page, and that crate's `PageConsole` gives what the page writes, which it bounds for the whole session |
| `device` | `DeviceLease`: Android (`adb`) and iOS simulator (`xcrun simctl`) device selection, install, launch, port forwarding, cleanup and a per-device file lock (`src/device/lease.rs`) |
| `evidence` | Uploads a project's baselines folder (tests/baselines) to remote workers and copies case evidence back, under the `acacia-test` size limits |
| `coverage`, `report` | `contract_coverage` against an `acacia-validation` catalog; `TestRunReport`, `write_json`, `write_junit` |
| `outputs` | `TestOutputs`: the artifact root (`caches/test-results` by default), contract catalog and report files the project's `testing` settings (`acacia_app::TestingSettings`) name, and the writing of those reports; a project can come from anywhere, so each of those paths must be relative and resolve inside it (`acacia_paths::project_relative`), or setup fails before anything is built or written |

## Key types

- `TestRunner`: holds the image builder, what opens a project's plans and the cancel flags of active
  runs. `TestRunner::new` builds with `project_image`; `TestRunner::with_builder` takes any builder.
- `PlayPlans`, `RunningGames`: the plans of a project and one set of games beside a case, as traits,
  so the unit tests run fake games. `CaseGames` holds every set of a case: that of its plan and one
  for each instance the test started.
- `TestRunRequest`: project, suite (`all`, `cargo`, `engine`), filter, tags, ids, host, target,
  runtime, device, presentation, GPU adapter and baseline update; the project's testing settings
  name where results go.
- `TestImage`: a built image: target, artifact, executable and bundle id.
- `TestRunReport`: run id, discovered count, every `TestResult`, the artifact root and optional
  `ContractCoverageReport`.

## Flow

1. `run` registers a run id and cancel flag, rejects invalid request combinations, reads the
   project's testing settings, then discovers cases from the selected suites: the engine image worker
   (`TestSessionRequest::Discover`) when `engine` is selected, and `cargo-nextest` (`nextest list
   --message-format json`, no doctests) for declared `[native_plugins]` Rust crates when `cargo` is
   selected. A cargo-only run never builds an engine image. Discovery and execution resolve the same
   pinned nextest version within the run budget.
2. Discovered ids must validate and be unique; the request selects
   cases, and an empty selection or an unknown requested id fails setup.
3. Each case gets its own worker, spawned for the image's target. Discovery and
   `TestHost::App` use the game test image; `TestHost::Editor` and `TestHost::Player`
   build theirs once per run, only for a selected case. App and Editor builds also
   build the plugin libraries the image loads. Rust cases on Web and cases that
   `check_test` refuses fail before that. A case with a plan starts its games first;
   its worker gets the launch values of the instance it replaces. Workers and nextest
   runs share the runner's pipeline cache.
4. The case uploads baselines, sends `TestSessionRequest::Start` (an Editor
   case on a native worker names the import worker installed beside the
   running tool, as `acacia build` finds it; a missing one fails only those
   cases), relays progress as `TestEvent`s, retains evidence into
   `<artifact root>/<run id>/<index>`, then shuts the worker down.
5. With a contract catalog, coverage is written to `coverage.json`; the report always goes to
   `results.json`, then to each JSON, JUnit and coverage report file the testing settings name.

## Invariants and decisions

1. One worker per case, so a crash or hang fails only that case and no state leaks between cases.
2. Target and managed runtime other than native and default need the Player host; a device selector
   needs an Android or iOS simulator target; a microphone grant needs an explicit device.
3. Device images must use a bundle id ending in `.acaciatests`, so a test install never replaces a
   real app; one lease file per device serializes runs across processes.
4. Remote workers see the fixed roots `/project`, `/artifacts` and `/user`; baselines that escape
   the project, are symlinks or exceed the per-file limit are refused.
5. Cleanup of browsers and devices runs on its own bounded budget, even after the caller cancels.
6. Coverage correlates authored covers claims with passing cases only; it does not qualify the
   catalog's evidence policies.
7. Starting a worker, with the games of its plan, and loading the project has a fixed limit; a
   case's `timeout_milliseconds` counts from its first frame and the worker enforces it. The runner gives up
   only on a frame that never ends, and its failure names the phase, the last frame and the last
   fixed tick.
8. A nextest override is strict, and other candidates must report the pin. The installer checks the
   archive's SHA-256. It and `stage_import_worker` publish by rename under a lock, with
   `write_executable` against `ETXTBSY`; a staged worker of the same bytes stays, because a starting
   worker hashes its own executable.
9. The builds of a plan's games are shared by a run, the games by nobody: each case starts its own
   and ends them after its worker. A game that ends first fails the case, before what the worker
   says, with its last lines. The test's world and presentation stay its own, whatever its instance
   says.
10. A test starts games of its own with `TestCommand::SpawnInstance`: each is one process, a server
    or a native client, built once per run and role and ended with the case as a plan's games are.
    The runner carries out those commands between two frames and answers with
    `TestSessionRequest::AdvanceInstances`: what the games published and printed, and how long a
    build held the case, which its time limit does not count. `max_instances` (8) bounds those
    running at one time, a name runs once at a time, and a start after a stop gets the next folder
    `instances/<name>/<start>/output.log`. `AwaitLaunchValue` blocks the case, never past its
    timeout or the limit of the test; a failure names the instance and its last lines.
11. Each run bundles its Player image into its `RunImages`, a `RunFolder` of its own kept until the run
    ends, so runs in one project folder never start each other's; they still share its staging and caches.

## Dependencies

- `acacia-test` (protocol and types), `acacia-validation` (catalogs), `acacia-process-supervisor`
  (channels, containment, cancellation, executable writes), `acacia-file-lock`,
  `acacia-web-bundle-server` (page server, headless browser, console), `acacia-download` (nextest
  archives), `acacia-paths` (install layout, project-relative check), `acacia-engine-identity`
  (libraries and nasm of a `cargo` run), `acacia-app` (`TestingSettings`); optional `acacia-asset`,
  `acacia-build`, `acacia-import`, `acacia-project`, `acacia-run` (a plan's other games),
  `acacia-gpu-test-support`.
- Dependents: `acacia-cli` (`project_test`) and `acacia-target-device-runner`.

## Features

- `build`: enables `acacia-core`, `acacia-build`, `acacia-import`, `acacia-project`, `acacia-run`,
  `project_image`, `TestRunner::new` and `stage_import_worker`.
- One feature per engine package, generated from
  `crates/acacia-engine-packages/catalog/packages.toml`, each forwarding to `acacia-build`;
  `acacia-rendering` also adds `acacia-gpu-test-support`. The default set turns on every package.

## Testing

- `src/tests/`: discovery, execution, build budget, cancellation, evidence, coverage, import worker
  staging, nextest installation, output paths, browser server and device leases over fake `adb` and
  `xcrun` scripts in `src/device/fixtures/`; `plan.rs`, `games.rs` and `instances.rs` run cases
  beside `fake_games.rs`; `player_image.rs` Player runs in one project folder.
- `tests/integration/`, one binary: ignored project suites (`native_project`, `managed_project`,
  `managed_editor_project`, `player_project`, `managed_player_project`, `managed_web_project`,
  `audio_project`, `video_project`) that build and run real fixture projects; `managed_project` also
  joins the real server of a plan, and it and `native_project` start a server and its clients from a
  test, in two runs at once; `native_project` also in one project folder. `examples/video_packaged.rs`
  prepares packaged video images.
- Steps: `fast.test-framework-runner`, `fast.test-framework-runner-docs`; the project steps
  `editor.project-tests-*`, `coreclr.project-tests-*`, `player.project-tests-*`,
  `web.project-tests-*` and `video.packaged-contract`, most by exact test name.

## Entry points

- `TestRunner` (`discover`, `run`, `cancel`, `cancel_all`), `run_image_case`, `project_image`,
  `contract_coverage`, `write_json`, `write_junit`; `cmd_test` in `acacia-cli` drives them for the
  `acacia test` command.

