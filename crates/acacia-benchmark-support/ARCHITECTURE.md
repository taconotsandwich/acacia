# acacia-benchmark-support

The workload side of the benchmark protocol: what a Cargo bench or example
calls to name its cases, record measurements, count instructions and
allocations, and read the sample projects `acacia-bench` stages, plus
shared fixtures for audio and engine tests.

Package: none. Zone: runtime.

## Responsibilities

- Speaks the protocol `acacia-bench` reads: one JSON line per measurement
  or context value, appended to the file named by `ACACIA_BENCH_OUTPUT`,
  and the sample map in `ACACIA_BENCH_SAMPLES`. Without
  `ACACIA_BENCH_OUTPUT` (a plain `cargo bench` or test) recording does
  nothing.
- Provides Criterion helpers that keep Criterion's bench ids and the
  registry's case ids the same.
- Provides test fixtures: a Rust audio plugin compiled on demand,
  in-process audio processors, RIFF and MIDI byte builders, mirror-source
  and soundfield helpers, and polling helpers.
- Its zone is runtime because `acacia-video`, which games link, declares
  it as an optional dependency of its `benchmarks` feature.

## Layout

| Module | Responsibility |
|---|---|
| crate root (`src/lib.rs`) | `BenchmarkSamples`, `BenchmarkSampleError` and the `criterion_case!`, `criterion_parameterized_cases!` and `criterion_parameterized_cases_with_setup!` macros |
| `record` | `set_case`, `record_measurement`, `record_context` |
| `instructions` | `Instructions`, a Criterion `Measurement` that starts and stops Callgrind around each iteration, and `instruction_group!` |
| `counting_alloc` | `ThreadCountingAllocator`, `MemoryOperations` and `allocations_during`, `bytes_allocated_during`, `measure_memory_operations`, `memory_operations_during`, `refusing_allocations_over` |
| `counting_alloc` (`src/counting_alloc/process.rs`) | `ProcessCountingAllocator` and `Heap` |
| `audio_plugin` | `AudioPluginFixture`: builds `src/audio_plugin_fixture.rs` into a shared library with `rustc`, from embedded copies of the fixture and `acacia-audio-plugin-api` |
| `audio_processor_fixture`, `wav_fixture`, `midi_dls_fixture`, `midi_file_fixture`, `reflection_fixture`, `soundfield_fixture` | Audio test inputs and reference helpers |
| `wait` | `wait_until` and `run_checked` |

## Key types

- `BenchmarkSamples::require`: checks that `ACACIA_BENCH_SAMPLES` holds
  exactly the requested sample ids, each an absolute canonical project
  directory named after its id with `<id>.acaprj`, an active import
  generation and a node-file v1 startup world, and derives each sample's
  workload seed with FNV-1a over its manifest, asset registry and world.
- `Instructions`: counts come from Callgrind dumps, so its duration
  accumulator is always zero.
- `ThreadCountingAllocator`: a `GlobalAlloc` over `System` that counts
  only on threads inside a measuring closure, and refuses allocations over
  a size only on threads inside `refusing_allocations_over`, so a test can
  show a fallible reservation fails cleanly without exhausting memory.
- `ProcessCountingAllocator`: a `GlobalAlloc` over `System` that counts
  every granted request of the whole process, on any thread. `Heap::now`
  reads the blocks and bytes allocated and held. It reads the frees before
  the allocations, so what is held can come out a little too high while
  other threads allocate, never too low.

## Invariants and decisions

1. A measurement must belong to a case: with recording on,
   `record_measurement` panics when no `set_case` ran on the thread, and on
   a negative or non-finite value.
2. The Callgrind client requests use `crabgrind`, which needs Valgrind's
   client-request headers, so the crate enables it only with the `callgrind`
   feature on Linux. Without it an `Instructions` measurement panics rather
   than report a count it cannot take; with it, it also panics unless
   `ACACIA_BENCH_CALLGRIND` says the process runs under the instruction
   runner.
3. A sample that is not exactly what the target declared is an error, so a
   workload never measures the wrong project.

## Dependencies

- `acacia-core` (`Fnv1a64`), `acacia-asset` (`ProjectImportStore`, with
  `authoring`), `acacia-audio-plugin-api`; `criterion`, `glam`, `toml`,
  `serde_json`, `tempfile`, `thiserror`; `crabgrind` on Linux with
  `callgrind`.
- Dependents: many engine crates as a dev-dependency for benches and tests
  (`acacia-ecs`, `acacia-net`, the audio crates, `acacia-test-runner`, ...),
  and optionally through
  the `benchmarks` features of `acacia-video`, `acacia-rendering3d-editor`,
  `acacia-audio-media-editor`, `acacia-audio-session-editor` and
  `acacia-dev-fixtures`.

## Features

- `callgrind`: enables `crabgrind` on Linux for Valgrind Callgrind client
  requests and exports `acacia_callgrind_start` and `acacia_callgrind_stop`
  for managed workloads. `acacia-bench` adds
  `acacia-benchmark-support/callgrind` to every instruction-count runner's
  build.

## Testing

- Unit tests in `src/tests/`: the case macros and sample validation
  against a staged sample project in a temporary directory
  (`src/tests/lib/mod.rs`), allocation counting and refusal on a thread, the
  `Instructions` measurement, and one file per fixture module.
- `tests/process_allocations.rs`: the counts of `ProcessCountingAllocator`.
  They are the whole process's, so its one test has a binary of its own.
- The RIFF builders are checked by reading their bytes back with
  `src/tests/lib/riff.rs`; the audio processor descriptors are driven
  through their callbacks as a host would. The plugin fixture builds
  against `acacia-audio-plugin-api`; `AudioPluginFixture::counts` reads a
  hand-written unload log, so no compiler runs in this crate's unit tests.
- Steps: `breadth.acacia-benchmark-support`.

## Entry points

- Workloads: `set_case`, `record_measurement`, `record_context`,
  `BenchmarkSamples::require`, `criterion_case!`, `Instructions`,
  `Heap::now`.
- Tests: `AudioPluginFixture`, `allocations_during`,
  `refusing_allocations_over`, `wait_until`.
