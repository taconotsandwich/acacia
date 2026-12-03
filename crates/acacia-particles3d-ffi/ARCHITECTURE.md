# acacia-particles3d-ffi

The C ABI that C# scripts use for 3D particle systems over
`CpuParticleSystem3D` and `GpuParticleSystem3D` of `acacia-particles3d`.

Package: `acacia-particles3d`. Zone: runtime.

## Responsibilities

- Exports authored-field reads and writes, playback, emission, effect
  parameters and particle access. Each export names the component by a
  `backend` byte: `1` CPU, `2` GPU.
- Holds no logic of its own: every export instantiates a generic in
  `acacia_rendering_ffi::particle_system` with the two 3D types and a
  `ParticleSystemMeta` of 3D error messages.
- Exports no events: `acacia-vfx` publishes them to `EngineEventQueue`,
  which scripts drain through `acacia_events_drain`.

## Layout

| Module | Responsibility |
|---|---|
| `particle_system` | The seventeen exports and their `META` |
| `component_probe` | `exists`: component kinds `31` (CPU) and `66` (GPU) |

## Key types

- `DOMAIN_FFI_EXPORTS`: the `particles3d` table, seventeen exports.

## Invariants and decisions

1. Every `#[unsafe(no_mangle)]` export is in the table and in
   `api/particle_system3d.toml`, read through `API_SOURCE_DIRS`; shared
   value types live in `crates/acacia-bindgen/api/particle_system.toml`.
2. The setter updates a system in place and never inserts one; a missing
   component or an unknown backend is a reported error.
3. Particle reads and writes work only on the CPU backend.

## Dependencies

- `acacia-particles3d`, `acacia-rendering-ffi`, `acacia-scripting-core`,
  `acacia-scripting-ffi`, `acacia-ecs`, `acacia-core`, `acacia-value`;
  `acacia-ffi-abi` on Windows MSVC. Dependent: `acacia-script-cs`.

## Testing

- `src/tests/`: the component probe, base kind included.
- `tests/integration/particle_system` runs the shared
  `ParticleSystemTestSuite` (`particle-test-support` of
  `acacia-rendering-ffi`) over the 3D exports; `particle_events` drains
  3D events from the engine queue.
- Steps: `breadth.acacia-particles3d-ffi`, `fast.bindgen-consistency`.

## Entry points

- The C exports, kept linked by `acacia-runtime` through
  `bindings/output/ffi_retain.rs`.
- `register` installs the component probe and retains the export table;
  `crates/acacia-script-cs/src/package_ffi.rs` calls it.
