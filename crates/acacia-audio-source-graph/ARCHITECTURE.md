# acacia-audio-source-graph

Procedural audio sources: a typed node graph of oscillators, clips,
granular voices, effects, math, triggers, delays, wind and modal impacts,
validated and prepared on the control thread and rendered one sample per
edge on the render thread. Games reach it through `acacia-audio`.

Package: `acacia-audio`. Zone: runtime.

## Responsibilities

- Owns the graph definition: `AudioSourceGraphDefinition`,
  `SourceGraphNode`, `SourceGraphNodeKind`, `AudioGraphSignal`,
  `AudioGraphValue`, `AudioGraphPin`, `GraphConnection` and `GraphOutput`,
  generic over a `ControlHost`.
- Validates structure, pin types and limits (`MAX_GRAPH_NODES`,
  `MAX_GRAPH_CONNECTIONS`, `MAX_GRAPH_INTERFACE_PINS`,
  `MAX_GRAPH_DELAY_SAMPLES`) and orders execution (`AudioGraphLayout`).
- Prepares a `AudioSourceGraph` program for a sample rate and instantiates a
  `GraphRenderer` for each play.
- Owns live controls (`GraphControl`), graph replacement
  (`AudioGraphReplacementState`) and control capture for replay
  (`GraphInputCapture`, `ReplayGraphInputs`).
- Owns composition of reusable subgraphs (`GraphComposition`,
  `GraphPreset`), the built-in `Wind` and `Modal` sources, effect presets
  (`PresetParameters`), and with `graph-authoring` the Audio Graph domain
  of the shared graph pipeline.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | Signals, values, pins, connections, outputs, the graph limits, `MixerHost`, `GraphTag` |
| `definition` | `AudioSourceGraphDefinition`, `SourceGraphNode`, `SourceGraphNodeKind` (input, constant, oscillator, clip, granular, effect, gain, mix, math, greater, select, delay, triggers, sample-and-hold, wind, modal) |
| `structure`, `validation`, `pins` | Serializable structure checks; pin schema checks against registered processors and execution order (`AudioGraphLayout`, `AudioGraphNodeLayout`, `AudioGraphInterfacePin`); `AudioGraphNodePin` |
| `playback`, `assets` | `AudioSourceGraph`, `AudioSourceGraphOptions`; clip resolution and `SourceGraphLoader` for `.acaciadata` definitions |
| `engine` | `SourceGraphDefinitionInternal`, the building, rehosting and runtime form of a definition for engine crates; `GraphRenderer`; `prepare` (the immutable `Program`), `render`, `delay`, `clip`, `controls` (`GraphControl`), `replacement`, `replacement_control`, `recording`, `snapshot` |
| `capture`, `replacement` | `GraphInputSender`, `GraphInputCapture`, `GraphInputReceipt`, `RecordedGraphInput`, `ReplayGraphInputs`; `AudioGraphReplacementState` |
| `composition`, `preset`, `impulse_response` | `GraphComposition`, `GraphPreset`; `PresetParameters`, `AudioEffectLookup`; impulse-response effect preparation |
| `wind`, `modal` | `WindOptions` (band-passed noise that follows a speed pin); `ModalOptions`, `ModalMode`, `ModalMaterial`, `MAX_MODAL_MODES` |
| `authoring` | `AudioGraphCompiler`, `lower`, `schema` (nodes, palette), `keys` (`graph-authoring`) |

## Key types

- `AudioSourceGraphDefinition<H>`: the asset. Its node kinds name pins by
  signal; audio pins carry 1 to 64 channels, value pins one typed value
  per sample, triggers at most one pulse per sample, with no implicit
  conversions.
- `AudioSourceGraph`: an immutable program with its resolved clips. `prepare`
  needs an `audio` output and takes an optional `finished` trigger;
  clones share only the program and assets, never processor state.
- `GraphRenderer`: one play's processors and buffers, built off the
  render thread. Every edge carries one sample, so feedback and
  value-rate modulation keep the same timing at any callback size.
  A node writes its output edge in place and touches only the channels
  of its pin; the channels above them stay zero. `GraphRenderer::sample`,
  `GraphVoice::sample` and `GraphClip::sample` write one frame into a
  slice the caller passes, one sample per channel, and never return a
  whole 64-channel frame. A clip may render ahead behind that call, but a
  rate, stop or restart acts on the very next frame.
- `GraphControl`: a bounded queue of named input writes; a full queue
  returns `AudioError::CommandQueueFull` and leaves the audio unchanged.
- `MixerHost`: the `ControlHost` with no device state, which the plain
  `AudioSourceGraphDefinition` alias uses.

## Flow

A definition comes from code, from `SourceGraphLoader`, or from the
`AudioGraphCompiler` lowering a shared graph document. `prepare`
validates pins against the registered effects, resolves clips on the
control thread and builds the `Program`. Each play calls `instantiate`,
which builds a `GraphRenderer` with its clip readers; streamed clips
cache a bounded opening and decode the rest on the stream worker. The
mixer renders it per block, and each `GraphControl` write reaches it at
the sample the write names.

## Invariants and decisions

1. Validation runs before anything executes: structure without
   processors, then pin schemas against registered processors without
   loading assets or building DSP.
2. A `Delay` node splits execution into a phase that reads its stored
   state and one that writes it; every feedback loop, value and trigger
   included, needs one of at least one frame.
3. `tail_seconds` renders after `finished` or key-off and bounds feedback
   loops that would never finish on their own.
4. Composition copies nodes under a namespace and leaves the parent
   unchanged on any error; a preset copies a definition and never alters
   prepared programs.
5. A rejected replacement leaves the previous graph active.
6. Program and control storage are charged to
   `AudioMemoryCategory::Dsp`.

## Dependencies

- `acacia-audio-core`, `acacia-audio-clock` (`ControlHost`, `DspClock`),
  `acacia-audio-codec`, `acacia-audio-dsp`, `acacia-audio-effects`,
  `acacia-audio-voice` (clip, granular and oscillator sources, effect
  presets), `acacia-audio-capture-api`, `acacia-binary`, `acacia-core`,
  `acacia-loader`, `acacia-graph` (`graph-authoring`); `rtrb`,
  `postcard`, `serde`.
- Dependents: `acacia-audio-mixer`, `acacia-audio-mixer-control`,
  `acacia-audio-capture`, `acacia-audio-bank`, `acacia-audio-device`,
  `acacia-audio-event`, `acacia-audio-ffi`, `acacia-audio`,
  `acacia-graph-import`, `acacia-audio-media-editor`.

## Features

- `graph-authoring`: the `authoring` module; turned on by the
  `graph-authoring` features of `acacia-audio-mixer`,
  `acacia-audio-device`, `acacia-audio-event`, `acacia-audio` and
  `acacia-audio-media-editor`.
- `test-support`: makes the private modules public; turned on by the
  mixer, capture, device, event and `acacia-audio`.
- `wav`, `convolution`: the matching codec and effect features; turned on
  by the mixer, device, event, ffi and `acacia-audio`.

## Testing

- Unit tests in `src/tests/`: `source_graph` (including the authoring
  palette, control snapshots, wind, modal banks, effect presets, runtime
  rendering, replay, replacement and node snapshots) and memory tests for
  programs, renderers, controls and delays, under `ThreadCountingAllocator`.
  Playback and authoring end to end are tested in
  `crates/acacia-audio-device/src/tests/source_graph_authoring`.
- Steps: `breadth.acacia-audio-source-graph.full`, and the
  `isolation.audio-default-lint`, `isolation.audio-2d-lint`,
  `isolation.audio-3d-lint`, `isolation.audio-ffi-lint` and
  `isolation.audio-wasm-lint` lints.

## Entry points

- `SourceGraphLoader` for `.acaciadata` source graph assets, and
  `AudioGraphCompiler`, which `acacia-graph-import` registers.
