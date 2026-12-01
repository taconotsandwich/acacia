# Particle system specification

This is the normative description of Acacia's particle system: what an effect
means, how a particle system plays it, and which parts of the API are frozen.
Rust, C# and the C ABI expose the same model; where they differ, this document
says so. It is also the crate's `spec` module, so the API docs link into it.

## Contents

1. [Model](#model)
2. [Backends and dimensions](#backends-and-dimensions)
3. [Backend capabilities](#backend-capabilities)
4. [Playback](#playback)
5. [Emission](#emission)
6. [Randomness and seeds](#randomness-and-seeds)
7. [Time](#time)
8. [Spaces](#spaces)
9. [Parameters](#parameters)
10. [Particle access](#particle-access)
11. [Events](#events)
12. [Drawing](#drawing)
13. [Level of detail, culling and budgets](#level-of-detail-culling-and-budgets)
14. [Effect documents](#effect-documents)
15. [Surfaces](#surfaces)

## Model

An **effect** (`ParticleEffect`, asset type `acacia.vfx.particleeffect`) says
what a system spawns, how its particles behave and how they draw. It does not
depend on dimension or backend. A **particle system** is a component on a node
that plays one effect. There is one component per dimension and backend:

| Component | Feature | Simulates on |
|---|---|---|
| `CpuParticleSystem3D` | `particles3d` | the CPU |
| `GpuParticleSystem3D` | `particles3d` | the GPU |
| `CpuParticleSystem2D` | `particles2d` | the CPU |
| `GpuParticleSystem2D` | `particles2d` | the GPU |

The component type is the backend: a system never changes backend on its own,
and swapping one component for the other starts over with no live particles. A
node plays at most one particle system per dimension; `acacia-build` fails a
build whose node carries a CPU and a GPU system of the same dimension. A node
may carry a 2D and a 3D system; they are independent.

`ParticleSystem3D` and `ParticleSystem2D` name the two systems of their
dimension together. In C# they are the abstract parents of the CPU and GPU
types. Their keys (`acacia.particles3d.ParticleSystem3D`,
`acacia.particles2d.ParticleSystem2D`) are component groups: a lookup or a
component reference typed by a parent accepts a node carrying either system,
and a node file that names a parent as a component fails to load with the
two systems to choose from.

A system's authored fields are per instance, the same on all four:

| Field | Default | Meaning |
|---|---|---|
| `effect` | nil | The effect to play. A system without an effect spawns nothing. |
| `seed` | `0` | The random seed (see [seeds](#randomness-and-seeds)). |
| `seed_mode` | `Fixed` | Whether every play replays `seed` or draws a new one. |
| `max_particles` | `0` | The most particles the system spawns up to; `0` takes the effect's `lifecycle.max_particles`. Raising it while playing keeps every live particle; lowering it kills none, and nothing spawns until fewer are alive. |
| `auto_play` | `true` | Whether a new system starts `Playing` (otherwise `Stopped`). |
| `simulation_speed` | `1` | How fast the system's time runs relative to the frame's; finite and not negative. |
| `sorting_order` | `0` | Draw order among systems (see [drawing](#drawing)). |
| `finished_action` | `None` | What happens to the node when the system finishes. |
| `parameters` | empty | Per-instance [parameter](#parameters) overrides. |

## Backends and dimensions

Every combination of dimension (2D, 3D) and backend (CPU, GPU) runs the same
core feature set from one compiled program: emission, shapes, initial values,
every modifier, sub-emitters, trails, sorting, blending, stretching, texture
sheets, local and world space, prewarm and seeking. "The same" means spawn
counts, the set of live particles and the playback lifecycle match exactly,
and per-particle values match within floating-point tolerance.

A backend runs some features the other cannot; those are listed under
[backend capabilities](#backend-capabilities). An effect that turns on a
feature its system's backend or dimension does not run is an **error**: the
system never falls back to another backend on its own. `validate_effect_for`
reports it, `acacia-build` fails a build that pairs such an effect with such a
system, and at runtime the feature is skipped with a one-time warning.

The GPU backend keeps its particles on the device. Its `particle_count` is the
device's count as of the latest readback, a few frames behind (and `0` on the
web, where there is no readback). A finishing GPU system never finishes
before its last particle has died: it finishes once a readback taken after
its last spawn counts none, a few frames after the CPU backend would. On the
web it waits out the longest lifetime any particle it released could have
(an `emit_with` lifetime and parameter values included) and then its
sub-emitters' longest, counted from its last spawn. Everything else about
its lifecycle is exact.

A 2D system lives in the XY plane: its shapes are 2D shapes, its noise is 2D,
and its particles never leave the plane. A `Mesh` render mode draws billboards
in 2D-only builds.

## Backend capabilities

This table is checked against `CAPABILITIES` by a test: a feature row here is
a promise. "2D" says whether 2D systems run the feature on the backends marked;
3D systems run every feature their backend does.

| Field | Feature | CPU | GPU | 2D |
|---|---|---|---|---|
| `collision.mode` | world collision (physics queries whose hits name the collider) | yes | no | yes |
| `collision.mode` | depth-buffer collision | no | yes | no |
| `events.death` | death events for game code | yes | no | yes |
| `events.collision` | collision events for game code | yes | no | yes |

Reading and writing individual particles is also CPU-only (see
[particle access](#particle-access)).

## Playback

A system is in one of four states:

| State | Simulates | Emits | Draws |
|---|---|---|---|
| `Playing` | yes | yes | yes |
| `Finishing` | yes | no | yes |
| `Paused` | no | no | yes |
| `Stopped` | no | no | no (no particle is alive) |

| Operation | Effect |
|---|---|
| `play` | From `Stopped`: start the effect from the beginning (after its start delay). From `Paused`: resume where it paused (`Playing` or `Finishing`). From `Finishing`: start a new play of the effect while the live particles stay. From `Playing`: nothing. |
| `pause` | Freeze a `Playing` or `Finishing` system, keeping its particles. |
| `stop` / `stop_with(StopEmitting)` | Stop emitting; the live particles finish their lifetimes (`Finishing`, then `Stopped`). A paused system stays paused and finishes once resumed. This is the default stop. |
| `stop_with(StopEmittingAndClear)` | Stop at once and remove every particle (`Stopped`). |
| `restart(keep_seed)` | Remove every particle and play from the beginning. |
| `clear` | Remove every live particle (sub-emitters' included), queued emit and queued seek, without changing the state. |
| `simulate(seconds, restart)` | See [time](#time). |
| `emit`, `emit_with` | See [emission](#emission). |

A system **finishes** when it is `Finishing` (its emission ended, or it was
stopped with `StopEmitting`), nothing is queued, and its last particle, its
sub-emitters' included, has died. It becomes `Stopped`, raises
`ParticleSystemFinishedEvent2D` or `ParticleSystemFinishedEvent3D`, and applies its `finished_action`: `None`
leaves the node as it is, `Disable` deactivates the node and its subtree, and
`Destroy` despawns them. Stopping with `StopEmittingAndClear` is not
finishing. A looping effect never finishes on its own.

A disabled component (or inactive node) neither simulates nor draws.

## Emission

An effect emits by `emission.rate_over_time` (particles per second),
`emission.rate_over_distance` (particles per unit the system moves) and
`emission.bursts` (a count at a time, repeated `cycles` times every `interval`
seconds, each fire happening with `probability`). Fractions carry from frame
to frame, so the long-run count does not depend on the frame rate.

`emit(count)` queues `count` particles for the next update, spawned like the
effect's own emission. `emit_with(count, params)` does the same with
`EmitParams` replacing the spawn position, velocity, lifetime, size, rotation,
angular velocity or color; unset fields keep what the effect would give.
`apply_shape_to_position` offsets an overridden position by the shape's sample
instead of replacing it. Positions and velocities are world space.

Emitting into a `Stopped` system starts it without its own emission: the
queued particles spawn, the system is `Finishing`, and it finishes once they
die. Every spawn, on either backend, respects the particle cap and the
global budget: one cap, `max_particles` or else the effect's, sizes the CPU
buffer and the GPU pool and limits spawns and writes.

## Randomness and seeds

Every random draw is a counter-based hash of the seed, the spawn index and the
channel, identical on both backends, so a system replays exactly from the same
seed. With `SeedMode::Fixed` every play uses `seed` as is. With
`SeedMode::Random` each play from `Stopped` and each `restart(false)` draws a
fresh seed derived from `seed`, so repeated plays and copies differ.
`restart(true)` keeps the current seed.

## Time

A system advances by the frame's delta times its `simulation_speed`. An effect
lasts `lifecycle.duration` seconds (or forever when unset), loops when
`lifecycle.looping`, and starts after `lifecycle.start_delay`.
`lifecycle.prewarm` starts a looping effect with a finite duration as if it
had already run exactly one full cycle.

`simulate(seconds, restart)` advances the system by `seconds` at its next
update and leaves it `Paused`: use it to start an effect partway through or
to scrub it. A seek, like a prewarm, runs whole 1/30 s steps and then one
shorter step for the rest, so it covers exactly `seconds` and replays the
same way at any frame rate. One seek or prewarm runs at most 10,000 steps
(about five and a half minutes); a longer one is cut short with a one-time
warning. With `restart` it first starts over
with the same seed; otherwise it continues from where it is (a stopped system
starts playing). Repeated calls add up. Events are not reported for skipped
time, and sub-emitters do not advance.

## Spaces

With `lifecycle.simulation_space = "Local"` particles live in the system's
space and move with its node; with `"World"` they stay where they spawned.
Forces given in world space (gravity, world-space velocity) are rotated into
local space for local systems. Everything the API hands out (particles,
events, emit parameters) is world space whatever the simulation space.

## Parameters

An effect declares named parameters (`[[parameters]]`, each a `name` and a
typed `default`: `Float`, `Int`, `Bool`, `Vec2`, `Vec3` or `Color`). Any value
can bind to one (`{ mode = "Binding", parameter = "name" }`). A system
overrides parameters per instance; other systems playing the same effect keep
the defaults.

A system runs with its override when one is set and has the declared type,
otherwise the declared default. An override of the wrong type is ignored with a
one-time warning. An override of a name the effect does not declare is kept
and applies once the system's effect declares it. Reading a parameter gives
the value the system runs with. A system takes on its effect's declarations
(and simulation space) in the first frame after the effect loads or is
swapped, whether or not it simulates: a stopped, paused or disabled system,
or one on a node without a transform, reads them too. Nothing is declared
before then.

Parameters are addressed by name (UTF-8 over the C ABI). An effect that
declares an empty or duplicate name fails validation. Rust also exposes the
hashed `ParameterId`.

## Particle access

A script can read the live particles of a CPU system (`read_particles`, C#
`GetParticles`) and replace them (`write_particles`, C# `SetParticles`), in
world space; Rust can also iterate them (`live_particles`) and write them from
an iterator (`write_particles_from`) without an intermediate buffer.

A read is a snapshot of the particles alive at that moment, in no specified
order; particles have no identity that lasts from one frame to the next. A
write replaces every live particle. The `i`-th particle written takes the
random seed of the particle a read would return `i`-th, and one written past
the live count draws a fresh seed, so a read-modify-write that keeps the order
and only drops or appends particles at the end keeps every survivor's
per-particle random values. A written color, size or rotation becomes the
particle's start value, which over-lifetime modifiers keep scaling. The first
`max_particles` written are kept (the effect's cap when it is `0`), and none
before the effect has loaded.

GPU systems keep their particles on the device and have neither call; over the
C ABI, the GPU backend code fails both with `InvalidArgument`.

## Events

| Event | Raised by | Carries |
|---|---|---|
| `ParticleDeathEvent2D` / `ParticleDeathEvent3D` | CPU systems whose effect sets `events.death` | emitter, position, velocity, lifetime |
| `ParticleCollisionEvent2D` / `ParticleCollisionEvent3D` | CPU systems whose effect sets `events.collision` | emitter, contact position and normal, the collider's entity |
| `ParticleSystemFinishedEvent2D` / `ParticleSystemFinishedEvent3D` | every system that finishes | emitter |

Rust systems read them as ECS events in the frame the simulation raised them.
C# scripts receive them one frame later, as `ParticleDeathEvent3D`,
`ParticleCollisionEvent3D` and `ParticleSystemFinishedEvent3D` for 3D systems and
the `*2D` types for 2D systems. The emitter is `null` in C# once its node is
gone. Events of one frame arrive in no specified order, within a kind and
across emitters.

## Drawing

A system draws for the cameras that see its node's render layers. Systems
draw in `sorting_order` (lower first, so higher shows on top); systems of the
same order sort by camera distance. Within a system, `render.sort` orders the
particles (`None`, `ByDistance`, `OldestFirst`, `YoungestFirst`).
`render.blend` is `Alpha`, `Additive`, `Premultiplied` or `Multiply`.
`render.mode` is `Billboard` (a camera-facing quad), `StretchedBillboard`
(stretched along the velocity by `render.stretch`), `Mesh` (the effect's mesh
per particle) or `Trail` (a ribbon through the particle's recent positions,
shaped by `render.trail` and sampled in time so its shape does not depend on
the frame rate).

## Level of detail, culling and budgets

`lod` scales spawning by the system's distance to the camera: the full rate
up to `near`, `factor` times the rate up to `far`, and nothing beyond `far`.
Particles already alive finish their lifetimes and keep drawing, so crossing
`far` never pops.

A system outside the view is not drawn. With `culling.simulate_off_screen`
(the default) it keeps simulating so it is in the right state when it comes
back into view; otherwise it pauses while culled.

`VfxBudget` caps the live particles of all systems together
(`global_particle_budget`); when it is reached, spawns are throttled and live
particles are never killed. `gpu_budget_bytes` caps the GPU backend's buffers:
a system that does not fit first reclaims released buffers, then runs with
fewer particles, and otherwise stays inactive with a one-time warning. It
never moves to the CPU. `cpu_budget_bytes` is advisory.

## Effect documents

An effect is a `.acaciadata` document with `type = "acacia.vfx.particleeffect"`
and `schema = 1`. Its sections are `parameters`, `lifecycle`, `emission`,
`shape`, `shape_options`, `initial`, `modifiers` (applied in order),
`render`, `collision`, `events`, `lod`, `culling` and `sub_emitters`; the
`ParticleEffect` docs describe every key. A value that can vary is a bare
constant or a table with a `mode`:

```toml
speed = 5.0
lifetime = { mode = "Range", min = 1.0, max = 2.0 }
size = { mode = "Curve", curve = { keys = [{ time = 0.0, value = 1.0 }, { time = 1.0, value = 0.0 }] } }
drag = { mode = "Binding", parameter = "wind_drag" }
```

`Expression` is reserved: it parses, and the validator rejects it.

A document is read strictly: an unknown key is an error. A document without
`schema`, or with any other version, is refused. Effects are always written
in the current schema. An effect the validator reports errors for does not
load.

The `tests/fixtures/effects` directory holds example effects that every
build decodes and validates.

## Surfaces

| Surface | Where | Frozen by |
|---|---|---|
| Rust | `acacia_vfx`, `acacia_particles2d` and `acacia_particles3d`, re-exported as `acacia::particles` | each crate's `tests/integration/api_surface.rs` and the multi-crate `public_api` snapshot |
| C# | `Acacia.Engine.Particles`, `.Particles2D`, `.Particles3D` | `ParticleApiSurfaceTests` against `ApiSnapshots/Particles.api.txt` |
| C ABI | `acacia_particle_system2d_*`, `acacia_particle_system3d_*` and the per-dimension event readers, in acacia-particles2d-ffi and acacia-particles3d-ffi (packages `acacia-particles2d` and `acacia-particles3d`) | the `particle_abi` snapshot in `acacia-bindgen` |
| Content | effect documents (schema 1) and the components' node-file fields | this document, the authored-field ledger and the example effects |

`acacia_vfx::unstable` is engine tooling (descriptor registration, shader
variant sets, GPU test hooks) and is not covered. Neither is anything private:
how particles are stored, the order they are kept, read or raised in, GPU
buffers and their layouts, shader bindings and runtime caches may all change
in any release, so long as the behavior described here holds.
