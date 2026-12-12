# acacia-audio-plugin-api

The native callback ABI that audio processor plugins and the engine share:
`#[repr(C)]` descriptors, callback types and the plugin entry symbol, with
no dependencies, so a plugin can build against it alone.

Package: none. Zone: runtime.

## Responsibilities

- Owns the layout of the processor ABI: `FfiAudioProcessorDescriptor`,
  `FfiAudioDspDescriptor`, `FfiAudioSpatializerDescriptor`, their
  parameters (`FfiAudioDspParam`, `FfiAudioProcessorParameter`,
  `FfiAudioProcessorValue`), the fixed `FfiAudioProcessorFormat`, and the
  plugin table `FfiAudioPluginDescriptor` of `FfiAudioPluginProcessor`s.
- Owns the threading and ownership contract written in the crate docs of
  `src/lib.rs`: which callbacks run on the audio thread, who owns buffers,
  parameter data and contexts, and when each is released.
- Holds no host, loader or DSP. It is `no_std` and `forbid(unsafe_code)`.

## Layout

| Module | Responsibility |
|---|---|
| `src/processor_abi_version.rs` | `AUDIO_PROCESSOR_ABI_VERSION`, also included by the browser bridge generator |
| `src/lib.rs` | The contract docs, `AUDIO_PLUGIN_DESCRIPTOR_SYMBOL` and the `Default` for `FfiAudioProcessorDescriptor`; includes `bindings/output/ffi_acacia_audio_plugin_api.rs` |

## Key types

- `FfiAudioPluginDescriptor`: what a plugin library exports at
  `AUDIO_PLUGIN_DESCRIPTOR_SYMBOL`; one `FfiAudioPluginProcessor` per
  processor, each with exactly one factory (`create_dsp` or
  `create_spatializer`).
- `FfiAudioProcessorDescriptor`: the callbacks a factory fills in.
  `Default` stamps `abi_version` and `struct_size` and leaves every
  callback `None`.

## Invariants and decisions

1. The types are generated: `acacia-bindgen` writes
   `bindings/output/ffi_acacia_audio_plugin_api.rs` from the types in
   `crates/acacia-audio-ffi/api/audio_processors.toml` whose `rust_owner`
   is `acacia_audio_plugin_api`. The same model emits the C header, so the
   Rust SDK and `acacia.h` share one definition.
2. The plugin table and the processor callbacks both carry
   `AUDIO_PROCESSOR_ABI_VERSION`. The host checks their version and
   `struct_size` before using their entry points.
3. Audio-thread callbacks (`process`, `reset`, setters, frame queries,
   direction updates) never allocate, free, block, panic or unwind.

## Dependencies

- None, enforced by `audio_plugin_abi_has_no_production_dependencies` in
  `crates/acacia-dev-policy/tests/integration/dependency_contract.rs`.
- Dependents: `acacia-audio-dsp` (wraps native descriptors),
  `acacia-audio-mixer` (loads plugin libraries), `acacia-audio-ffi`,
  `acacia-benchmark-support`; `acacia-audio` and `acacia-bindgen` in
  tests.

## Testing

- The crate defines no tests; `breadth.acacia-audio-plugin-api` is listed
  in `ROWS_WITHOUT_TESTS`.
  `c_processor_descriptors_match_the_standalone_rust_sdk` in
  `crates/acacia-bindgen/tests/integration/audio_processor_abi.rs` checks
  every layout against the emitted C header (`breadth.acacia-bindgen`),
  and `fast.bindgen-consistency` checks the generated file is current.

## Entry points

- `AUDIO_PLUGIN_DESCRIPTOR_SYMBOL` (`acacia_audio_plugin`): the symbol a
  plugin exports and `acacia-audio-mixer` resolves in
  `crates/acacia-audio-mixer/src/processor/plugin/native/manifest.rs`.
