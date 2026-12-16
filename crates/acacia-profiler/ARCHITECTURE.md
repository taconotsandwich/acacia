# acacia-profiler

The engine's CPU and GPU frame profiler data model: per-thread scopes,
counters and gauges, the per-frame record and its ring buffer, the
editor snapshot, and optional bridges to Chrome Trace JSON, Tracy and
`tracing`.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- Owns the recording API in `scope`: `begin`, `begin_static`, `end`,
  `ScopeGuard`, `counter` and `gauge`, gated by one process-wide switch
  (`set_enabled`, `is_enabled`).
- Owns the frame record types: `ProfilerFrame`, `PhaseTimings` (the seven
  ECS phases and the fixed-update iteration count), `SystemTiming`,
  `SpanRecord`, `CounterRecord`, `GaugeRecord` and `GpuPassTiming`.
- Owns `FrameCollector` and `ProfilerState`, the ring buffer of the last
  frames, and `ProfilerSnapshot` for the editor UI and IPC.
- Owns `ProfilerConfig`, `ProfilerDetailLevel` and `ProfilerTarget`.
- Times nothing by itself: the ECS schedule supplies phase and system
  timings, and `ProfilerPlugin` in `acacia-app` assembles each frame.

## Layout

| Module | Responsibility |
|---|---|
| `config` | `ProfilerConfig`, `ProfilerDetailLevel`, `ProfilerTarget` |
| `data` | The frame record types; durations serialize as microseconds |
| `scope` | Thread-local span stack, counters and gauges, the name interner, worker merging |
| `snapshot` | `ProfilerFrameSummary`, `ProfilerFrameRange`, `ProfilerSnapshot` |
| `state` | `FrameCollector`, `ProfilerState` |
| `trace_export` (`export`) | `export_chrome_trace` |
| `gpu` (`profiler-gpu`) | `GpuFrameTimings`, `timestamp_delta` |
| `tracy` (`profiler-tracy`) | Tracy switch, `frame_mark`, `scope`, `TracyScope` |
| `tracy_gpu` (`profiler-tracy-gpu`) | `TracyGpuContext`, `TracyGpuFrame`, `TracyGpuSpan` |
| `tracing_layer` (`tracing-layer`) | `ProfilerTracingLayer` |
| `src/script.rs` | Empty opt-in script surface (scripts use `Profiler` through `acacia-script-rs`) |

## Key types

- `ProfilerConfig`: off by default, `Standard` detail, GPU profiling on
  and a ring of 300 frames.
- `ProfilerState`: a `VecDeque` of `ProfilerFrame`s with a capacity of
  at least 1; `push` evicts the oldest, `get` finds a frame by number,
  `append_gpu_passes` adds GPU timings to a frame already recorded, and
  `snapshot` builds trailing summaries plus one selected frame, the
  latest when the selection is absent or evicted.
- `ThreadFrameSamples`: one thread's spans, dropped-span count, counters
  and gauges, drained by `take_thread_samples`.
- `ProfilerTracingLayer`: a `tracing_subscriber` layer that opens a scope
  on span enter and closes it on exit.

## Flow

`ProfilerPlugin` in `acacia-app` keeps `ProfilerState` as a resource and
turns scope recording on only at `Detailed` detail, where it also sets
the frame origin so span starts are frame-relative. The parallel executor
in `acacia-ecs` hands that origin to its workers, drains each worker's
samples when it joins, and appends them on the calling thread. In the
next frame's `EarlyUpdate` the plugin takes the previous frame's ECS
phase and system timings and the thread's samples, builds a
`ProfilerFrame` and pushes it. GPU timings arrive frames later and are
attached by frame number. The editor reads `snapshot` or
`export_chrome_trace`.

## Invariants and decisions

1. With recording disabled every call returns at once and a
   `ScopeGuard` is inactive. Disabling also clears the calling thread's
   stack, samples and interned names.
2. Each thread keeps at most `MAX_SPANS_PER_FRAME` completed spans;
   further spans, merged worker spans included, are counted as dropped,
   never stored.
3. Names are interned per thread up to 16384 entries; past that a span
   keeps an owned name and a counter or gauge sample is discarded.
4. Counters sum signed deltas with saturation; gauges keep the last
   finite value. Both drain sorted by name.
5. `timestamp_delta` honours the reported counter width and returns
   `None` for a delta of half the range or more, or a backwards counter
   of unknown width, so a wrap or reset never becomes invented time.
6. The Tracy switch is separate from the recording switch; a live Tracy
   scope ends even when Tracy reporting is turned off inside it.
7. No `unsafe` code (`forbid(unsafe_code)`).

## Dependencies

- No workspace crates. External: `serde`; `serde_json` with `export`;
  `tracing` and `tracing-subscriber` with `tracing-layer`;
  `tracy-client` with `profiler-tracy`; `web-time` on `wasm32`.
- `acacia-ui-api` reaches it through `acacia-ecs`, and
  `dependency_contract` (`ui_api_depends_only_on_shared_descriptors`)
  limits that crate's first-party closure to a set that includes this
  crate, so a first-party dependency here breaks that check.
- Dependents: `acacia-ecs` and `acacia-app` behind their `profiler`
  features, `acacia-render` (which forwards the GPU and Tracy features),
  `acacia-gpu`, `acacia-material`, `acacia-tween`, `acacia-inspection`
  (whose `profiler` feature turns on `export`), `acacia-runtime`,
  `acacia-script-host`, `acacia-scripting-ffi`, the editor crates and
  `acacia`.

## Features

- `profiler` (default): gates no code here; the GPU and Tracy features
  imply it, and dependents key their own `profiler` features on it.
- `profiler-gpu`, `profiler-tracy`, `profiler-tracy-gpu`: the `gpu`,
  `tracy` and `tracy_gpu` modules; with `profiler-tracy` every recorded
  scope also opens a Tracy span.
- `export`: `trace_export`. `tracing-layer`: `tracing_layer`.

## Testing

- `src/tests/`: one directory per module (`config`, `data`, `gpu`,
  `scope`, `snapshot`, `state`, `trace_export`, `tracy_gpu`); `snapshot`
  and `trace_export` pin their output with `insta` snapshots.
- `breadth.acacia-profiler` runs the default features.
- `isolation.profiler-tracy-tests` runs the library tests with every
  feature.

## Entry points

- `scope::begin`, `scope::end`, `ScopeGuard`, `counter`, `gauge`.
- `ProfilerState::new`, `FrameCollector`, `ProfilerState::snapshot` and
  `export_chrome_trace`.
- `script`: empty opt-in script surface; scripts use `Profiler::counter` and `Profiler::gauge` through `acacia-script-rs`.
