# acacia-audio-dsp

The host side of native audio processors: it turns a plugin's
`acacia-audio-plugin-api` descriptor into an engine `AudioEffectProcessor` or
`HrtfSpatializer` that the mixer can run on the render thread.

Package: `acacia-audio`. Zone: runtime.

## Responsibilities

- Validates a processor descriptor, copies its name and parameter
  metadata, and owns the foreign callback context from then on.
- Wraps each native instance so a failing or misbehaving callback can
  never corrupt the mix: it silences output instead.
- Charges every factory and instance to the `AudioMemoryCategory::Dsp`
  budget of `acacia-audio-core` before any foreign code runs.
- Does not load libraries or resolve symbols; `acacia-audio-mixer` does
  that and passes the descriptors in.

## Layout

| Module | Responsibility |
|---|---|
| `processor` | `NativeEffectFactory`, its `NativeEffect` processor and `NativeEffectFactoryInternal` |
| `src/processor/native.rs` | `Registration` (callbacks, fault and instance counters, the context lease) and `Instance` (one foreign instance, its format and fault flag) |
| `src/processor/parameters.rs` | Parameter descriptor checks, storage sizing, defaults and conversion to `FfiAudioEffectParameterValueView` |
| `src/processor/spatializer.rs` | `NativeSpatializerFactory`, its stereo `HrtfSpatializer` and `NativeSpatializerFactoryInternal` |

## Key types

- `NativeEffectFactory`: an owned, cloneable factory. `create` builds one
  `AudioEffectProcessor` for a fixed block size, channel count and sample rate;
  `fault_count` and `live_instances` report health.
- `NativeSpatializerFactory`: the same for spatializers; `create` makes a
  one-frame stereo renderer driven by `set_direction`.
- `NativeEffectFactoryInternal` and `NativeSpatializerFactoryInternal`:
  `with_owner` keeps a loaded library alive through an owner `Arc`, and
  `in_use` tells the mixer whether a plugin can be unloaded.

## Flow

`acacia-audio-mixer` resolves a plugin's processors and calls
`with_owner` (or a caller calls `from_descriptor`). The factory checks
the ABI version, struct size, required callbacks and parameter count,
reserves storage, then copies metadata. `create` reserves the instance's
storage, calls the foreign `create` off the render thread, applies the
default parameters and queries latency and tail. On the render thread
`NativeEffect` forwards `process`, `reset` and `set_param`; the last
`Registration` lease calls `release_context` after the final instance is
destroyed.

## Invariants and decisions

1. Admission comes first: storage is reserved before metadata is copied,
   context ownership taken or foreign `create` called, and a rejected
   registration leaves the context with the caller.
2. A failed callback, a wrong format or a mismatched block faults the
   instance: output is zeroed and stays silent until a `reset` succeeds.
   Repeated faults count once. Non-finite samples are replaced with zero.
3. The host owns parameter values. Accepted values are mirrored and
   reapplied after `reset`, so foreign resets cannot drop them; a
   rejected setter leaves the mirror unchanged.
4. A spatializer's latency is read once at creation and must not change
   with direction; a change faults the instance.
5. The render-thread paths do not allocate; the tests run under the
   counting allocator of `acacia-benchmark-support` to prove it.

## Dependencies

- `acacia-audio-plugin-api` (the ABI), `acacia-audio-core` (`AudioError`,
  `AudioMemory`), `acacia-audio-effects` (`AudioEffectProcessor`,
  `AudioEffectParameterInfo`, `validate_processor_name`),
  `acacia-audio-spatial` (`HrtfSpatializer`), `acacia-ffi-abi` (the checked
  reads of a descriptor's parameters, names and data defaults).
- Dependents: `acacia-audio-mixer`, `acacia-audio-mixer-control`,
  `acacia-audio-source-graph`, `acacia-audio-device`, `acacia-audio-ffi`.

## Testing

- `src/tests/processor/` with fake callback tables: parameter copies and
  real-time bounds, fault and reset, context release, concurrent
  creation, formats refused before the plugin's `create`, `in_use` with
  clones and live instances, spatializer direction, and budget ordering
  in `storage`.
- Steps: `breadth.acacia-audio-dsp.full`, and
  the `isolation.audio-default-lint`, `isolation.audio-2d-lint`,
  `isolation.audio-3d-lint`, `isolation.audio-ffi-lint` and
  `isolation.audio-wasm-lint` clippy steps.

## Entry points

- `NativeEffectFactory::from_descriptor` and
  `NativeSpatializerFactory::from_descriptor` for callers that hold a
  descriptor; `with_owner` for `acacia-audio-mixer`'s plugin loader.
