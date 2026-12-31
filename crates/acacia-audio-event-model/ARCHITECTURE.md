# acacia-audio-event-model

The authored audio model: `AudioEvent` with its instruments,
music containers and timeline, and the typed `schema` documents editors
author, each with its validation and binary loader. It holds data and
rules only; `acacia-audio-event` plays it.

Package: `acacia-audio`. Zone: runtime.

## Responsibilities

- Owns the serde shape of an event asset and every rule that refuses one:
  the `Validate` impls of `AudioEventDefinition`, `Instrument`, timeline,
  transition, music and dialogue checks, and the nesting rule in
  `reference`.
- Owns the typed documents in `schema`: state groups, conversion
  profiles, language variants and the MIDI sampler document, and the
  loaders for those and for the spatial documents of
  `acacia-audio-spatial`.
- Lists every asset reference a definition holds, so importers rewrite
  and the runtime resolves the same set.
- Holds no clip data, no voices, no mixer state and no ECS; definitions
  name clips and events by reference only.

## Layout

| Module | Responsibility |
|---|---|
| `event` | `AudioEvent`, `StealingMode`, `AudioEventLoader`; the reference walk and the top-level validation |
| `instrument`, `command` | `Instrument` (command, snapshot, nested, layered, single, multi, scatterer, programmer, switch, playlist, music switch, dialogue), `EventLayer`, `SelectionMode`; `EventCommand` |
| `switch`, `music_switch`, `playlist`, `dialogue`, `stinger`, `sequence`, `layer_crossfade`, `child_options` | Containers and their parts: `SwitchContainer`, `MusicSwitchContainer` and its `MusicTransitionRule` matrix, `MusicPlaylist`, `DialogueEvent`, `StingerTable` and `MusicSync`, `SequenceSettings`, `LayerCrossfade`, `ChildOptions` |
| `timeline`, `tempo`, `transition` | `Timeline` with markers, regions and `TimelineAction`s; `TimelineTempo` and `SegmentCues`; `EventTransition` and its `TransitionDestination` |
| `reference` | `MAX_EVENT_NESTING`, `REFUSED_NESTING`, `validate_nesting`, `validate_event_targets`, `started_references`, parameter override checks |
| `automation`, `parameter_value`, `time_stretch` | Automation target checks against the instrument and bus; `ParameterValue` (set, glide toward the target, read); time-stretch option checks |
| `selection` | `Random`, `SelectionState` and `Selections`, the selection state the runtime keeps per container, in `AudioMemory` |
| `schema` | `AudioStateGroup`, `AudioConversionProfile` (`CONVERSION_TARGETS`), `AudioLanguageVariants`, `MidiSamplerDocument`; `src/schema/loaders.rs` holds the document loaders |
| `engine` | For engine crates: the definition inside an `AudioEvent` or `AudioLanguageVariants`, and that of a loaded event handle |

## Key types

- `AudioEvent`: the loaded asset (`acacia.audio.audioevent`), which
  scripts hold and engine crates open through `engine`.
- `AudioEventDefinition`: what the asset authors:
  bus, priority, instance limit and stealing, the `Instrument`,
  parameters, automation, voice presets (effects, sends, modulators),
  timeline and fades. `from_value` decodes and validates in one step.
- `Instrument`: what an event plays. Only instruments that own voices
  (`InstrumentInternal::owns_voices`) may carry voice presets or a
  timeline; nested, snapshot and command instruments act through a child
  or the mixer.
- The traits named with an `Internal` suffix (`InstrumentInternal`,
  `AudioEventInternal`, `SwitchContainerInternal`,
  `MusicSwitchContainerInternal`, `DialogueEventInternal`, ...): queries
  the runtime needs that are not part of the authored surface.

## Invariants and decisions

1. One reference walk. `walk_asset_references!` expands both
   `asset_references` and `asset_references_mut` in one fixed order, so
   readers and importers cannot disagree. A convolution impulse response
   is a reference only with `convolution`; an empty one is left out of
   the mutable walk.
2. One nesting rule. `validate_nesting` refuses a cycle or more than
   `MAX_EVENT_NESTING` levels with `REFUSED_NESTING`; the importer, the
   authoring editor and the runtime (`acacia-audio-event`, `reference`)
   apply the same constant and message. Only references that start an
   event count (`started_references`): stops, parameters and transitions
   reach what already runs.
3. Documents are validated where they are decoded: every loader goes
   through `from_value`, so an invalid document never loads. Errors name
   the field path through `nested_field`.
4. Start overrides must name a local parameter of the started event and
   be finite; at most 64 per start (`validate_override`).
5. `selection` and `parameter_value` hold runtime state here so both the
   runtime and the tests share one implementation of picking and
   parameter glides; `Selections` charges its names to `AudioMemory`.

## Dependencies

- `acacia-audio-core` (errors, memory, validation helpers),
  `acacia-audio-clock` (fades, quantization), `acacia-audio-mixer`
  (parameters, automation, concurrency names, transition late policy),
  `acacia-audio-voice` (voice presets, sends, modulators, time stretch),
  `acacia-audio-spatial` (listener selection, spatial documents),
  `acacia-audio-effects`, `acacia-audio-midi`; `acacia-core`,
  `acacia-binary` and `acacia-loader` for assets and loading.
- Dependents: `acacia-audio-event`, `acacia-audio-bank`,
  `acacia-audio-device`, `acacia-audio-import`, `acacia-audio-ffi`,
  `acacia-audio` (re-exports), the editors
  `acacia-audio-authoring-editor` and `acacia-audio-media-editor`, and
  `acacia-editor-app` (`audio-editor-tests`).

## Features

- `convolution`: makes a convolution reverb's impulse response an asset
  reference of the event. Turned on by the `convolution` features of
  `acacia-audio`, `acacia-audio-event`, `acacia-audio-device` and
  `acacia-audio-ffi`.
- `test-support`: no behavior of its own; `acacia-audio-event` and
  `acacia-audio-device` turn it on with theirs.

## Testing

- Unit tests in `src/tests/`, attached to their modules by `#[path]`:
  `event` round-trips the footstep example against an `insta`
  snapshot and checks both reference walks agree, `automation` uses
  `proptest`, plus child override cases. `instrument`,
  `layer_crossfade`, `dialogue`, `switch`, `music_switch`, `playlist`,
  `reference`, `timeline`, `transition`, `tempo` and `time_stretch` pin
  each rule that refuses a document and the queries their `Internal`
  traits and grids answer (`gain`, `best_path`, `slot`, `resolve`, grid
  lines, nesting depth). `selection` pins the seeded draw sequence, each
  mode's choices and the memory selections charge; `parameter_value`
  pins glides; `schema` pins the conversion codec and rate rules and the
  references each document lists. Playing the model is tested in
  `acacia-audio-event`.
- Steps: `breadth.acacia-audio-event-model.full`, and the
  `isolation.audio-default-lint`, `isolation.audio-2d-lint`,
  `isolation.audio-3d-lint`, `isolation.audio-ffi-lint` and
  `isolation.audio-wasm-lint` steps.

## Entry points

- `AudioEventLoader` and the `schema` loaders, registered with the
  `AssetServer` by `AudioPlugin` in `acacia-audio-event`.
