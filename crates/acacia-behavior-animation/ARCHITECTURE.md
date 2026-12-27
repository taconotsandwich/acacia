# acacia-behavior-animation

The engine's animation tasks for behavior graphs: native tasks that play,
stop, wait on and observe sprite and pose animation and set pose
parameters, the listing the editor's palette shows of them, and the plugin
that registers them.

Package: `acacia-behavior`. Zone: runtime.

## Responsibilities

- Implements the `acacia.animation.*`, `acacia.animation2d.*` and
  `acacia.animation3d.*` task types as `acacia_behavior::engine::NativeTask`s.
  A brain's graph binds its task nodes of those ids to them, and the
  behavior runtime runs them; no host language implements them.
- Declares each type's configuration fields, which a graph's saved
  configuration is checked against when it binds.
- Decides which engine package owns which task type, for the world a game
  runs and for the editor alike.
- With `graph-authoring`, gives each type its palette name, category,
  tooltip, choice enum types, choice sources and claims.

## Layout

| Module | Responsibility |
|---|---|
| `lib` | `TASK_GROUPS`, `task_types` and `BehaviorAnimationPlugin` |
| `playback` | Target resolution, failure logging, keyed playbacks, `PlaybackRun` (an owned playback from claim to release), and the `stop-playback` and `wait-for-playback` tasks |
| `sprite`, `skeletal2d`, `skeletal2d_graph`, `parameter2d` | `observe-finished`, `observe-frame`, `play-sprite-clip` on `SpriteAnimator`; `play-track-clip`, `observe-montage-slot`, `observe-tag`, `play-montage`, `play-state`, `queue-state`, `set-bool`, `set-int`, `set-float`, and `fire-trigger` on `Animator2D` |
| `pose` | `observe-montage-slot`, `observe-tag`, `play-montage`, `play-state` and `queue-state` on `Animator3D` |
| `parameter` | `set-bool`, `set-int`, `set-float`, `set-vector3` and `fire-trigger` on `Animator3D` |
| `catalog` | The palette listing of each type (`graph-authoring`) |

## Key types

- `TASK_GROUPS`: the task types in groups, each with the engine packages
  that own it.
- One `NativeTask` per task id, and its configuration, decoded once per
  graph binding.
- `TaskFailure`: why a task failed, logged with the task id.
- `KeyedPlayback`: what a playback key holds, shared by every task of one
  brain through the brain's native task state.
- `PlaybackRun`: an owned playback a task starts, waits on and releases.

## Flow

1. `BehaviorAnimationPlugin` registers the task types of the packages the
   project enables into the world's `NativeTaskSet`.
2. A graph binds; each typed node of one of these ids gets its decoded
   configuration.
3. A task's first tick resolves its target: 0 is the brain's owner, any
   other identifier is what the host bound with
   `BehaviorInstance::bind_target`. A play task issues a playback handle
   and its owner, writes the play, and holds the playback under its key.
4. Later ticks read the playback's result until it ends.
5. Exit stops what the task still holds and releases its owner.

## Invariants and decisions

1. Tasks reach the animators only through `acacia_animation_core::engine`,
   `acacia_animation2d::engine`, `acacia_animation3d::engine` and the
   animators' public methods. Every write goes through `TaskWorld::write`,
   so it is deferred while the host defers script writes and applies in
   the order the tasks made it.
2. Playback owners come from `NativeTaskSet::issue_owner`, so two brains
   on one animator never share one.
3. An activation's exit releases the owner it issued on its target, which
   ends what that owner still plays and drops its parameter overrides. A
   playback that a `WhenStarted` task leaves under a key plays on, even
   once the brain stops, until the key holds another or a stop task ends
   it.
4. A failure logs through `tracing::error!` with the task id and its
   `TaskFailure`, then fails the task. A dead target is `InvalidTarget`;
   a live one without the animator is `MissingAnimator`.
5. Keyed playbacks live in a `BTreeMap` in the brain's native task state,
   so a key outlives a graph swap.
6. A project has the sprite tasks with `acacia-animation2d`, the pose and
   parameter tasks with `acacia-animation3d`, and the shared tasks with
   either. The features say what a build can offer, `TASK_GROUPS` what a
   project gets of it: an editor has every package compiled in, and offers
   only what the open project's game has.
7. Saved graphs hold the ids, the field names and the choice names, so
   each of them is part of the saved format. The enum types of choice
   fields are `acacia.animation.<Type>`, `acacia.animation2d.<Type>` and
   `acacia.animation3d.<Type>`.

## Dependencies

- `acacia-behavior` (engine task host), `acacia-app` (plugin),
  `acacia-core` (playback handles and owners), `acacia-ecs`,
  `acacia-loader` (assets), `tracing`.
- Optional: `acacia-animation-core`, `acacia-curve`, `acacia-value` (with
  `animation2d` or `animation3d`); `acacia-animation2d`; `acacia-animation3d`
  and `glam` with `animation3d`.
- Dependents: `acacia-runtime`, `acacia-behavior-editor`.

## Features

- `animation2d`: the shared, sprite, and 2D skeletal track tasks.
- `animation3d`: the shared and the pose tasks.
- `graph-authoring`: the palette listing, with
  `acacia-behavior/graph-authoring`.
- The animation packages turn on `animation2d` and `animation3d` as weak
  features of their entries; the crate itself is in `acacia-behavior`.

## Testing

- `tests/integration/`: graphs of task nodes, bound against the types the
  plugin registers, run on an app with the animation runtimes, writes
  deferred and applied as a script host does. `binding` covers the packages
  that own a task and refused configurations, `playback`, `sprite`, `pose`
  and `parameter` each task's behaviour, `rust_brain` a task under the
  `AgentBrain` of a `#[script]`, and `catalog` the palette listing.
- `src/tests/`: what a playback key holds after a task (`playback`,
  `sprite`, `pose`), which `key` reads from the crate's private state, and
  the task ids (`ids`). It also holds the scene and the task nodes that
  the integration tests mount from there.
- `behavior_authored` in `acacia-editor-integration` mounts `assets` and
  `sprite_clip` and runs the sprite play under a C# `AgentBrain`
  (`coreclr.editor-behavior-authored`): its playback is released when the
  brain stops, its script is detached, or its owner or target is destroyed.
- Steps: `breadth.acacia-behavior-animation`;
  `animation.scheduling.feedback.managed-observes`,
  `animation.identity.stale-completion.managed-key`,
  `animation.native-managed.owner-gone.managed-sprite-stop`,
  `animation.native-managed.owner-gone.managed-pose-stop`,
  `animation.native-managed.owner-gone.managed-target`,
  `animation.assets.references.managed-binding` (sprite) and
  `animation.assets.references.managed-binding-pose` run its tests by
  exact name.

## Entry points

- `task_types(has_package)`: the task types of a project, which the
  editor's behavior catalog lists.
- `BehaviorAnimationPlugin::new(has_package)`, added after `BehaviorPlugin`
  by `acacia-runtime`.
