# acacia-animation3d

Skeletal 3D animation: baked skeleton, clip, skin, morph, montage, retarget and motion-database assets, the compiled
Animation Graph and evaluator, and the systems driving `Animator3D` entities and handing poses to skinning, sockets and
physics.

Package: `acacia-animation3d`. Zone: runtime.

## Responsibilities

- Owns the animation asset types and loaders, all encoded through `asset_codec`, and the Animation Graph: descriptor,
  `compile_descriptor`, evaluator, hot-reload state transfer and the authoring compiler.
- Owns `Animator3D` and its companions: montage and state playback with `PlaybackTable` results, parameters, tags, root
  motion, IK, inertialization, motion matching, retargeting, bone LOD, clip streaming, rollback snapshots and inspection
  readings.
- With `native-scripts`, gives Rust scripts the `Animator3D` calls that read past the animator (skeleton bones, root
  motion, graph and montage assets, ragdoll state) and the `BlendShapes` calls, running the engine code the C ABI runs.
- Holds no C ABI (`acacia-animation3d-ffi`), no source-file importer (`acacia-animation3d-import`,
  `acacia-model-import`) and no editor UI.

## Layout

| Module | Responsibility |
|---|---|
| `asset_codec`, `math` | Built without `runtime`: encode and decode of every baked asset; `slerp_shortest` |
| `skeleton`, `skinning`, `morph`, `pose`, `blend` | `Skeleton3D` and its LOD layouts; `Skin3D` (the mesh's `SkinInfluences` and bind correction; bytes of another shape fail as `AssetError::Deserialize`), `SkinningData`; morph targets and `MorphWeights`, with `MorphTargetData` as `acacia-render3d`'s `MorphTargetSource`; `PoseBuffer` and `PoseArena`; lerp, additive and masked blends |
| `clip`, `clip_source` | `AnimationClip3D` with ACL-compressed curves (`src/clip/acl_curve.rs`, `src/clip/acl_keyframes.rs` over `gidgee` for ACL v10/v13) and segmented streaming; `AnimationClipSource` resolution through an optional retarget map, `ClipStreamCache`, `ClipStreamingBudget`; per sampler of an evaluation (`ClipSampler`), the last pose and the curve segment of each bone it read, so a playing clip searches its keys only where playback jumps, and both are dropped with the frame that stops using them |
| `graph` | `descriptor` (`AnimationGraphDescriptor`, `AnimationGraph3DLoader`), `node` (`GraphNode`, `AnimationGraph3D`), `eval` (`GraphInstance`, playback channels), `hot_reload`, `lod`, `parameter` (`AnimationVector3`); `authoring` with `graph-authoring` |
| `components` | `Animator3D`, `SkeletonRef`, `SkinRef`, `PoseOutput`, `TransformAnimationTarget3D`, `SocketAttachment3D`; play requests, `AnimatorState`; `script_world` (`native-scripts`), the `ScriptCtx` calls of `Animator3D` |
| `blend_shapes` | `BlendShapeError`; `script_world` (`native-scripts` with `runtime-render`), the `ScriptCtx` calls of `BlendShapes`. They and the exports behind the C# `BlendShapes` run one set of rules, `engine::blend_shapes`, and refuse with one `BlendShapeError`. `BlendShapes` reads the morph target asset through the host's asset table, so an asset the host cannot load reads as `Missing`, as the exports read one the asset server cannot load. Both write weights in place to `ScriptedMorphWeights`, which `AnimationRuntimePlugin` requires beside each `MorphTargetRef`, so a weight reads back in the callback that set it |
| `montage`, `root_motion`, `socket` | `Montage3D` and `MontageSection3D`; `RootMotionDelta`; `SocketAttachmentCache` |
| `ik`, `fbik`, `inertialization`, `motion_matching`, `retarget`, `ragdoll` | Two-bone and chain IK, full-body IK, inertialized transitions, `MotionDatabase` with `MotionMatchAsyncQueries` (answered on an `acacia_core::WorkerPool`), `RetargetMap`; `RagdollMapping3D`, authored bone, body and weight rows with a recovery root, each body's placement against the controller taken before its first physics step (during `AnimationRagdollPrepare`, or in `AnimationPhysicsDrive` right after `PhysicsSync3D` if its first world transform arrived later in the same tick), before any check or skeleton, kept row by row and in `AnimationSnapshot`, and turned into its frame in its bone's space against the rest pose once every row has one and the skeleton loads; `RagdollControl`, the runtime state `AnimationRuntimePlugin` requires beside each mapping |
| `systems`, `state_codec` | `evaluation` (`evaluate_single_entity`, `SkinnedMorphSyncCache`), `render_sync` (`runtime-render`), `cadence`, `lod`, `simulation`, `evaluation_cache`, `evaluation_samples`, `controller_outputs`, `presentation`, `clip_evictions`, `root_motion`, `socket_attachments`, `physics_coupling`, `frame_demand`, `AnimationSnapshot`, `checkpoints` (`CHECKPOINT_DOMAIN_3D` capture), `benchmarks`; snapshot identity hashing |
| `runtime_plugin`, `plugin`, `node_descriptors` | `AnimationRuntimePlugin`, `AnimationPlugin3D` (`runtime-render`), node component descriptors |
| `inspection`, `debug`, `hydrate` | `AnimatorInspectionProvider`, `AnimationPreview`; `AnimatorDebug3D`; loading import-store artifacts into an editor world through an `ArtifactReader`, which hears of each that does not decode |
| `engine` | Engine-internal asset/animator constructors, accessors and `checked_write` validation/apply helpers; `engine::ragdoll`, the ragdoll transition check and state read, both keyed on the authored mapping; `engine::blend_shapes`, the node, asset-state, name, index and weight rules of a blend-shape call, the byte its error crosses the C ABI as, and the reads and clear of `ScriptedMorphWeights` |
| `src/script.rs` | Explicit opt-in script API re-exports |

## Key types

- `AnimationGraph3D`: a compiled graph: `GraphNode`s in evaluation order, each writing its own `u8` slot of a `PoseArena`,
  so a graph holds at most 255 nodes, plus the `ParameterLayout`, the per-entity state size and per-node debug metadata.
  Scripts name its parameters through it (`float`, `bool`, `int`, `trigger`, `vector3`) as typed handles and never
  build a graph.
- `Animator3D`: the per-entity controller: a `GraphInstance`, parameters set and read through those handles (found by
  interned name), active and outgoing montages, the `PlaybackTable` of play results, tags, update mode, LOD and level.
- `AnimationSnapshot`: an entity's rollback snapshot around an `AnimatorState`. `AnimationCheckpoints` stores the
  checkpoints scripts of both languages capture, behind a host-built trait object; an `AnimationCheckpoint` owns one.
- `AnimationEvaluationCache`: per-entity scratch kept between passes: pose
  bindings, presentation history, cadence and clip streams.

## Flow

1. `AnimationRuntimePlugin` registers components, loaders (`register_animation_loaders`), node
   descriptors and resources, and installs `AnimEvaluate`, `RootMotionApply` and
   `AnimationTransformPropagate` in `Phase::LateUpdate` for `Frame` animators and in
   `Phase::FixedUpdate` for `Fixed` ones. A `Fixed` animator advances by what acacia-app's
   `TimeState::fixed_step_secs` says a fixed step is on its clock; a `Frame` one by its clock's delta.
   Transform propagation runs only when a transform, `Parent` or socket it reads was added, written or made active;
   removal hooks mark the node that loses its parent or its socket.
2. Per animator, `animation_evaluate` resolves skeleton and graph (a missing graph, or one authored for another
   skeleton, writes the rest pose), binds the LOD layout, applies cadence, advances montages, runs
   `evaluate_recorded_with_instance`, writes `PoseOutput`, `SkinningData`, morph weights and `RootMotionDelta`, and
   emits `AnimationTagEvent`s.
3. With `runtime-render`, `AnimationViewLod` in `Phase::EarlyUpdate` picks
   each `View` animator's level from the last render LOD, and
   `AnimationPlugin3D` adds `Phase::PreRender` sets for controller outputs,
   transform targets, skinning and morph sync and sockets, ordered before
   `FrustumCull` and `CollectDrawLists`, and registers `SocketAttachment3D`
   in `WorldPlacedComponents`, so world pose reads keep the socket's pose.
4. With `physics`, `AnimationRagdollPrepare`, `AnimationPhysicsDrive` and
   `AnimationPhysicsBlend` order themselves around the 3D physics step.

## Invariants and decisions

1. Rendering never advances an animator: `AnimationUpdateMode` picks the one clock that does, and `Phase::PreRender`
   draws presentation history.
2. Play requests queue on the animator and apply in its next evaluation; outcomes return after it, and a follow-on
   starts on the update its predecessor's clip ends. Handles are issued at once (`issue_playback`) because script
   commands are deferred.
3. A montage never replaces a slot's playback by accident: every play names a `SlotReplacement` or takes the montage's
   authored one, and a slot keeps at most `MAX_OUTGOING_MONTAGES_PER_SLOT` fading montages.
4. A graph reload keeps what plays where it can: `transfer_state` matches nodes by debug metadata, not state offsets; a
   playback whose channel the reloaded graph lacks is lost.
5. Skeleton bones are parent-before-child (`Skeleton3D::validate`). Bone LOD compacts the evaluated skeleton, but
   authored bone indices and masks address the full one. Every angle a graph holds, joint limits too, is in radians.
6. `TransformAnimationTarget3D` binds to the nearest ancestor controller, so each instance of a model drives its own.
7. `AnimationGraph3DLoader` refuses a `FootPlacement` node unless the crate is built with `physics`. `BoneMaskLoader`
   comes from `acacia-animation-core` and is registered alongside the 3D asset loaders in `register_animation_loaders`.
8. Checkpoints are canonical (`state_codec`), and restoring against
   another compiled graph fails whole (`AnimationStateError::GraphMismatch`).
9. Inspection only reads; `AnimationPreview` runs a graph in a world of
   its own, stepped by its owner, who drains its asset events.
10. Only frame-clock animators without ragdoll or root motion skip evaluations (`AnimationEvaluationCadence`);
    fixed-clock animators evaluate every tick.
11. Morph sync never blends vertices on the CPU. Scripted weights override
    animated ones by name; active targets go to the renderer in target order
    with one shared `MorphTargetSet` per morph asset. Skinned meshes pass
    them to `SkinnedMeshRenderer`; static meshes morph through
    `SkinnedMeshGpuStore::prepare_static_morph` into one persistent buffer,
    published as a vertex override until weights clear.
12. A script call reaches the world only through `ScriptCtx` and `AssetHandle`, which a plugin image may call: it reads
    a loader handle's id, never its payload, and borrows the asset through the host's asset table. `set_graph_instance`
    binds the graph with `acacia_script_host::engine::store_loader_handle`, so the host makes and drops the handle;
    a checkpoint handle reaches its entries, which hold loader handles, only through the store's host vtable.
    `Animator3D` implements `CallAccess` with what the calls reach, which `call_read` or `call_write` grants a script.

## Dependencies

- `acacia-core`, `acacia-binary`, `acacia-value`, `acacia-curve` always (plus `gidgee` for ACL key storage); `runtime` adds
  `acacia-animation-core`, `acacia-ecs`, `acacia-app`, `acacia-loader`, `acacia-node`, `acacia-api-desc`,
  `acacia-derive`, `acacia-reflect`, `acacia-events`, `acacia-inspection`; `runtime-render` adds `acacia-gpu`,
  `acacia-mesh`, `acacia-render3d`; `physics` adds `acacia-physics3d` and `acacia-animation-core/physics`;
  `graph-authoring` adds `acacia-graph`; `native-scripts` adds `acacia-script-host` for `ScriptCtx`.
- Dependents: `acacia`, `acacia-runtime`, `acacia-animation3d-ffi`, `acacia-animation3d-editor`,
  `acacia-animation3d-import`, `acacia-model-import`, `acacia-gltf`, `acacia-fbx`, `acacia-cloth`, `acacia-build`,
  `acacia-graph-import`, `acacia-graph-editor`, `acacia-timeline-editor`, `acacia-editor-manifest`.

## Features

- `runtime`: everything beyond `asset_codec` and `math` (`acacia`/`acacia-runtime` `acacia-animation3d`).
  `runtime-render`: `AnimationPlugin3D`, render sync and view LOD (with `acacia-rendering3d`). `physics`: ragdoll
  coupling, foot placement and `PhysicsWorld3D` (with `acacia-physics3d`).
- `native-scripts`: `runtime` and the `ScriptCtx` calls of `Animator3D`, its ragdoll ones also with `physics` (with
  `script` of `acacia`).
- `authoring`: asset encoding, clip compression, the motion-database builder
  and the `RagdollMapping3D` builders (importers, editor host). `graph-authoring`:
  `graph::authoring` (`AnimationGraphCompiler`, `AnimationGraphSchema`).
  `benchmarks`: `systems::benchmarks` workloads.

## Testing

- `src/tests/` mirrors the modules; `systems::tests` needs `runtime-render`, so `graph::eval::tests` also judges blend
  spaces; `systems::timing_tests` and `systems::lod_tests` need `runtime`. Test builds count allocations with
  `ThreadCountingAllocator`. `tests/fixtures/` holds golden descriptor encodings; `benches/` its criterion benches.
- `components::script_world` tests run a `ScriptCtx` in a `ScriptHarness` whose asset seam reaches the test binary's
  own asset table, and from declared scripts written with `#[script]` of the `acacia-script-rs` dev-dependency; the
  self dev-dependency turns `native-scripts` on in every test build. `engine::blend_shapes` tests judge each rule;
  the `blend_shapes::script_world` tests run them through `BlendShapes` and need `runtime-render`.
- Steps: `breadth.acacia-animation3d` (`authoring`), `.blend-shapes` (the `BlendShapes` tests, with `runtime-render`), `formal.reachability.benchmark-workloads`,
  `gpu.animation-morph-target` (`acacia-rendering3d-shader-aot` `mesh_deform`), and exact-name steps in
  `.config/just/verify/animation.just` (`animation.playback.*`, `scheduling.*`, `identity.*`, `preview.*`) and
  `animation-inspection.just` (`layers.*`, `inspection.*`).

## Entry points

- `AnimationRuntimePlugin` (`acacia-runtime`, `acacia-editor-manifest`); `AnimationPlugin3D` (`acacia-rendering3d`).
- `register_animation_loaders`, `register_animation_node_descriptors`; `AnimatorInspectionProvider`, `install_animation_inspection`, `AnimationPreview`.
- `hydrate_animation_assets`, `refresh_animation_assets`, `encode_clip_graph_descriptor`, `compile_authored_animation_graph`, `AnimationSnapshot::capture`, `engine::checkpoints::CHECKPOINT_DOMAIN_3D`.
- `script`: opt-in script surface re-exporting 3D animation assets, `AnimationVector3`, `Animator3D`, and `BlendShapeError` and `BlendShapes`, which `acacia` has in `rendering3d`.
