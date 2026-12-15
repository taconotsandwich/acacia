# acacia-audio-media-editor

The editor's audio media tools: the asset preview and Clip Audition
window, the Audio Input, Audio Recording and MIDI Sampler windows, and,
behind features, the Audio Graph window and the `Audio` track of the
scene timeline.

Package: `acacia-audio`. Zone: tooling.

## Responsibilities

- Owns the `AudioPreview` asset preview provider for sound files and
  audio events, and the windows that audition, capture, record and
  sample sound in engines of their own, apart from the game.
- Owns the MIDI sampler document's panel and its document check, and
  brings finished takes into the project.
- With `graph`, gives the shared graph panel the audio palette and
  diagnostics (`AudioGraphEditorSchema`) and auditions the open graph.
  With `timeline`, describes the `Audio` track and plays scrub grains.
- Keeps no device, engine or voice open while idle, and never plays on
  the frame tick.

## Layout

| Module | Responsibility |
|---|---|
| `preview` | `AudioPreview` (`acacia-audio.preview`), its worker thread (`src/preview/engine.rs`), `Audition` and `Transport` commands, `PreviewCounters` and `SharedCounters` |
| `preview::graph` | Live audition of an Audio Graph: `compile_audition`, `AuditionProgram`, `GraphAuditionError`, an engine that swaps to each saved version |
| `media::audition`, `media::waveform` | `ClipAuditionWindow`, the transport over the preview's clip; `Peaks` computed off thread and cached by content in `Waveforms` (`WaveformError`) |
| `media::input` | `AudioInputWindow`: options, permission, monitoring, counters and microphone recording; `InputBackend` and `LiveInput` |
| `media::recording` | `RecordingWindow`: one bus of the project's mixer written to a file, in real time or offline; `FinishedTake` and its import |
| `media::midi` | `MidiSamplerWindow`, the sampler panel and document (`MIDI_SAMPLER_DATA_TYPE`, `sampler_template`), the sampler rig |
| `media::worker`, `media::controls` | The `Rig` thread behind each media window; `Bindings`, which writes only changed values to a window's document |
| `graph` | `AudioGraphEditorSchema`, `AudioGraphCreateError`, `create_graph`, `create_empty_graph`, `AudioGraphWindow` (`acacia-audio.graph`) |
| `timeline` | The `Audio` track descriptor (`src/timeline/track.rs`) and the scrub (`ScrubStatus`, `scrub_status`) |
| `timeline::grain_workload`, `media::input::close_workload`, `media::midi::close_workload` | Benchmark workloads (`MidiWorkloadError`), built for tests or `benchmarks` |

Window documents sit under `editor-assets/media/` and
`editor-assets/graph/`, embedded with `acacia_editor_rs::package_asset!`.

## Key types

- `AudioPreview`: answers asset preview requests from a worker thread
  that owns the preview engine; selecting an asset opens and describes
  its clip and plays nothing.
- `Audition`: what the Clip Audition window asks of the preview's clip;
  `audition` sends it, `audition_status` reads the answer.
- `Rig` and `Worker`: a media window's engine and devices live on one
  thread, which takes commands and publishes a status the window reads
  each update.
- `FinishedTake`: a closed take file written outside the project, which
  the window imports whole into the project's assets/audio/recordings.

## Flow

1. A window or the preview starts its worker on first use and calls
   `follow_play`, so the game has the output while it plays.
2. Window actions become rig commands; the rig thread opens the device
   or engine only on Start, Load or Play, renders on its tick, and
   writes its status.
3. The window's update reads the status, writes changed values through
   `Bindings`, and brings in any `FinishedTake`.
4. With `graph`, each saved version of the open graph compiles off to
   the side and the running voice moves to it through the runtime's
   graph replacement.
5. With `timeline`, `on_code_loaded` registers the `Audio` track once per
   process and attaches the scrub; sampling a clip posts a grain that a
   worker plays and then lets go.

## Invariants and decisions

1. An engine lives as long as one audition, take, capture or grain;
   whatever ends it closes the device and frees the clip, so an idle
   tool holds none.
2. Nothing that opens a device or renders runs on the frame tick; it runs
   on a worker thread, and dropping a worker waits a bounded time for its
   rig to stop.
3. A capture, sampler or recording ends when the game starts, the
   document closes or the window closes, and lets go of held notes
   first. Graph auditions run only in Edit mode.
4. A take is written outside the project and imported whole, so the
   importer never sees half a file.
5. A graph version that cannot play leaves the running graph sounding;
   no audio window keeps its own graph document, the graph routes of
   `acacia-graph-editor` commit, undo and reload it.
6. The scene timeline plays in C# (`AudioTrackBinder`); Rust only
   scrubs, so the scrub has nothing to pause, loop or stop.
7. Waveform peaks are keyed by content, so reimporting the same bytes
   reuses them and different bytes miss.

## Dependencies

- `acacia-editor-protocol` for `register`. Behind `shell`:
  `acacia-audio-session-editor` (catalog, document panels, preview
  output, `follow_play`), `acacia-audio`, `acacia-audio-codec`,
  `acacia-audio-mixer`, `acacia-audio-event-model`, `acacia-app`,
  `acacia-editor-rs`, `acacia-script-rs`, `serde_json` and `toml`;
  `acacia-editor-build` builds the assets.
- `graph` adds `acacia-audio-source-graph`, `acacia-graph`,
  `acacia-graph-editor` and `acacia-core`; `timeline` adds
  `acacia-timeline-editor`, `acacia-editor`, `acacia-binary` and
  `toml_edit`.
- Must not depend on `acacia-editor-app`
  (`nothing_depends_on_the_editor_app`) or on
  `acacia-audio-workspace-editor`, which would be a cycle.
- Dependents: `acacia-audio-workspace-editor` (opens the windows, creates
  graphs), `acacia-editor-app`.

## Features

- `shell` (default): the preview and the media windows. Without it only
  an empty `register` builds.
- `graph`: the Audio Graph schema, window and live audition. Turned on
  by `acacia-audio-workspace-editor/graph` and by the `acacia-graph`
  package's editor entries in `crates/acacia-editor-app/Cargo.toml`.
- `timeline`: the `Audio` track and scrub, turned on the same way by
  `acacia-audio-workspace-editor/timeline` and the `acacia-timeline`
  package.
- `benchmarks`: the workloads and the `grain_timing` and `media_close`
  examples, measured through the audio-editor-grain and
  audio-editor-media-close entries of `benchmarks.toml`.

## Testing

- `src/tests/` mirrors the modules. Engines run with
  `PreviewOutput::Manual`; input tests put a synthetic microphone behind
  an `InputBackend`, and MIDI tests use `src/media/midi/fixture.rs`.
- `editor` includes the session editor's `src/tests/editor.rs`, and
  `initialize_editor_registry` in `src/tests/registry.rs` installs the
  session editor's and this crate's registrations: the MIDI sampler panel
  and the Clip Audition window run on a linked editor's presentation.
- Windows run end to end in `acacia-audio-workspace-editor`'s
  integration tests.
- Steps: `breadth.acacia-audio-media-editor`,
  `breadth.acacia-audio-media-editor.doc`,
  `breadth.acacia-audio-workspace-editor.audio-tools`,
  `breadth.acacia-audio-workspace-editor.integration`,
  `formal.reachability.benchmark-workloads`.

## Entry points

- `register`, called from `crates/acacia-editor-app/src/package_editors.rs`
  with `editor-package-acacia-audio`: the MIDI sampler panel and document
  check.
- `#[editor_window]` windows: `ClipAuditionWindow`, `AudioInputWindow`,
  `RecordingWindow`, `MidiSamplerWindow`, `AudioGraphWindow`.
- `#[asset_preview_provider]` `AudioPreview`; `#[graph_schema]`
  `AudioGraphEditorSchema`; `on_code_loaded` and `on_code_unloading` hooks
  of `timeline`.
- `build.rs` compiles `editor-assets/` as the `acacia-audio` package's
  editor assets.
