# acacia-audio-mixer-editor

The Audio Mixer window of the editor: the pages that edit the project's
mixer settings (buses, routing, effects, HDR, concurrency, bus bindings,
output), the snapshot, state group and voice effect pages, and the
console and live rack that act on the game playing.

Package: `acacia-audio`. Zone: tooling.

## Responsibilities

- Owns `AudioMixerWindow` and the pages it shows over the mixer settings
  file (`MIXER_SETTINGS_PATH`), plus the pages for snapshot, state group
  and event documents, all declared with the `audio_panel!` macro of
  `acacia-audio-session-editor`.
- Plans every command as edits checked against the mixer's own rules
  before anything reaches a file. Holds no bus state outside the
  settings file and the documents.
- Registers the `"audio.bus"` name scope (`AUDIO_BUS_NAME_SCOPE`) so zone
  fields that name a bus list the project's buses.
- Computes no mix itself: blends, HDR windows and output trials are
  measured by running the audio runtime.

## Layout

| Module | Responsibility |
|---|---|
| `mixer` | `AudioMixerWindow` (`acacia-audio.mixer`), `register`, re-exported plan functions, and typed errors (`MixerPlanError`, `MixerDocumentError`, `LiveMixError`, `OutputHostError`) |
| `mixer::plans`, `mixer::panel` | Bus add, rename, remove and volume as `FieldEdit` lists; the Buses page; a rename reaches every event and snapshot under one undo group |
| `mixer::routing`, `mixer::routing_panel` | Parents, sends and taps, sidechains, VCAs, `removal_consequences` and `routing_problems` |
| `mixer::rack`, `mixer::rack_panel`, `mixer::live_rack` | A bus's effect chain as the file holds it (`BusChain`, `ParamPlace`), and the chain the game plays (`LiveRack`, `LiveTarget`) |
| `mixer::voice_rack`, `mixer::voice_rack_panel` | The chain an event gives each voice, up to `CHAIN_LIMIT` effects, beside the processors the game registers |
| `mixer::console`, `mixer::console_panel` | `Console`, `Strip`, `BusSwitch`, meters and clip state; `MixSource` and `LiveMix` |
| `mixer::hdr`, `mixer::hdr_panel` | One HDR window per bus, its level view measured through the runtime, and a window sent to the game |
| `mixer::snapshot_mix`, `mixer::snapshot_panel` | A snapshot's bus volumes and effect values, and `audition` of weighted `Layer`s |
| `mixer::state_group`, `mixer::state_group_panel` | States, their snapshots and the transition table of a state group document |
| `mixer::concurrency`, `mixer::concurrency_panel` | Concurrency groups, their rules and ducking, and conflicts with the project's events |
| `mixer::bus_bindings`, `mixer::bus_bindings_view`, `mixer::bus_bindings_panel` | Global parameters that drive bus state and bus meters that feed parameters |
| `mixer::output`, `mixer::output_panel` | Requested versus actual output, device list, `Trial` of a request through an `OutputHost` |
| `mixer::bus_scope` | `AUDIO_BUS_NAME_SCOPE` and `project_audio_bus_choices` |

Each page's document sits under `editor-assets/mixer/`, embedded with
`acacia_editor_rs::package_asset!`.

## Key types

- `AudioMixerWindow`: a `DocumentDeck` opened on the mixer settings; its
  `on_update` drives the output, console and rack pages, and hiding or
  closing it releases the console and rack.
- `Console`: one fader gesture at a time, the edit the connection still
  owes, and clipped buses. `plan_apply` turns the open gesture into one
  labelled `FieldEdit` list.
- `MixSource`: the game a page reads and sends `AudioLiveEdit`s to.
  `LiveMix` implements it over the session's `LiveLink`;
  `set_mix_source` injects another, as the tests do.
- `OutputHost`: device enumeration and trial opens. `SystemOutputHost`
  is the real one; `set_output_host` replaces it.

## Flow

1. The deck opens the mixer settings as a `DocumentSession`; each page
   is keyed by the data type it edits (`MIXER_DATA_TYPE`,
   `SNAPSHOT_DATA_TYPE`, `STATE_GROUP_DATA_TYPE`, `EVENT_DATA_TYPE`).
2. A page action calls a `plan_*` function over the document text. Mixer
   settings commands return `FieldEdit`s applied with `edit_fields`
   through the settings journal; document commands return the whole text
   through `merge_document`, so comments and unknown keys stay.
3. A console gesture plays on the game through `MixSource::send` and
   writes nothing; Apply writes it as one edit, Cancel sends back the
   level the game had.
4. Snapshot audition and HDR views build a headless `App` with
   `AudioPlugin::without_output`, play a known clip and read the bus
   levels.

## Invariants and decisions

1. Every settings command is checked whole (`checked`, the config's own
   `to_value_table`) before the first edit, because the settings journal
   does not validate the mixer's rules.
2. A bus keeps its id across a rename, so the game keeps routing to it.
   Removing a bus retires its id in `retired_buses` with the bus its
   sound goes to, and is refused while any field of the mixer still
   names the bus.
3. A cross-document rename runs under one `UndoGroup`; if any document
   refuses, the whole step is undone, so the project never holds a
   half-renamed bus.
4. Mute, solo, pause and bypass have no key in the file and act only on
   the playing game.
5. A live rack holds the `AudioEffect` the game gave; when the game
   replaces the effect, an edit is refused instead of reaching the
   replacement.
6. Blending belongs to the runtime: `audition` measures the real mix with
   and without the layers and never computes a weighted sum.
7. Bus bindings take global parameters only, since a bus is shared by
   every instance.
8. Output trials run on their own thread and the window's update collects
   the answer; nothing touches a device on a frame.
9. The console and rack pages read the game only while on show; hiding
   the window calls their `out_of_view`.

## Dependencies

- `acacia-editor-protocol` for `register`. Behind `shell`:
  `acacia-audio-session-editor` (deck, panels, catalog, live link),
  `acacia-audio`, `acacia-audio-mixer`, `acacia-audio-mixer-control`,
  `acacia-audio-effects`, `acacia-app` and `acacia-loader` for headless
  measurement and settings decoding, `acacia-bindgen` for bus ids
  (`audio_bus_gen`), `acacia-zone-editor` for the name scope,
  `acacia-editor-rs` and `acacia-script-rs` for windows and assets, `serde`,
  `serde_json`, `thiserror`, `toml`; `acacia-editor-build` builds the assets.
- Must not depend on `acacia-editor-app`
  (`nothing_depends_on_the_editor_app`) or the dependents below (a cycle).
- Dependents: `acacia-audio-workspace-editor` (opens the window),
  `acacia-audio-authoring-editor` (`event_group_problems`),
  `acacia-audio-monitor-editor` (`param_place`, `parse_release_mode`),
  `acacia-editor-app`.

## Features

- `shell` (default): the whole window and every page. Without it only
  an empty `register` builds. Turned on by `acacia-editor-app` and by the
  `shell` features of the workspace, authoring and monitor editors.

## Testing

- `src/tests/mixer.rs` and `src/tests/mixer/`: plans with no editor, plus
  console, HDR and snapshot tests against a real headless mixer, with
  scripted `MixSource` and `OutputHost` doubles.
- The `src/tests/mixer/*_panel.rs` files attach to their panel modules:
  what a page makes of typed fields and fader actions, and what it sends a
  scripted `MixSource`, with no editor.
- `editor` includes the session editor's `src/tests/editor.rs`, and
  `initialize_editor_registry` in `src/tests/registry.rs` installs the
  session editor's and this crate's registrations: pages that need a
  `PanelHost` or an `EditorGui` run on a linked editor's presentation.
- The window and pages run end to end in
  `crates/acacia-audio-workspace-editor/tests/integration/audio/audio_mixer/`.
- Steps: `breadth.acacia-audio-mixer-editor`,
  `breadth.acacia-audio-mixer-editor.doc`,
  `breadth.acacia-audio-workspace-editor.audio-mixer`.

## Entry points

- `register`, called from `crates/acacia-editor-app/src/package_editors.rs`
  with `editor-package-acacia-audio`: adds `AUDIO_BUS_NAME_SCOPE` and every
  page.
- `AudioMixerWindow`, declared with `#[editor_window]`.
- `set_mix_source` and `set_output_host` for hosts and tests.
- `build.rs` compiles `editor-assets/` as the `acacia-audio` package's
  editor assets.
