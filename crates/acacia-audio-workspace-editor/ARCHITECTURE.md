# acacia-audio-workspace-editor

The audio package's top editor crate: the Audio window, the hub that
creates audio documents and opens every other audio window, and the
tests that run the whole audio editor inside a real editor.

Package: `acacia-audio`. Zone: tooling.

## Responsibilities

- Owns the `acacia-audio.window` window (`AudioWindow`): the hub that
  creates events, snapshots and, with `graph`, audio graphs; opens the
  windows of the sibling audio editor crates; shows the game's audio in
  Play; and the deck that shows an opened event, snapshot, state group,
  surface material or conversion profile.
- Composes the package's editor: with `shell` it links every sibling
  audio editor crate, so their windows, panels and checks reach the
  editor app through one dependency.
- Checks the composition: every registered panel and save check of the
  package, across all the sibling crates, against the documents and
  fixtures they name.
- Holds the end-to-end tests of the audio editor: the sibling crates test
  their own parts without an editor, and run against one here.
- Holds no document machinery: the deck, panels, checks and live link
  come from `acacia-audio-session-editor`.

## Layout

| Path | Responsibility |
|---|---|
| `src/lib.rs` | The empty `register`; the test registry of the sibling crates |
| `src/window.rs` | `AudioWindow`: the hub buttons, the deck and the live line |
| `editor-assets/audio.html` | The hub document, compiled by `build.rs` |
| `src/tests/document.rs` | The panel and check registry rules |
| `src/tests/document/check.rs` | The save checks against `testdata/audio-refused` |
| `tests/integration/` | The audio editor in a running editor |
| `examples/audio_live/` | The `audio-live` example: the hub's live line against a remote inspection server |

## Key types

- `AudioWindow`: the hub. It holds the `DocumentDeck`, the name typed for
  the next document, and a `LiveLink` from `LiveLink::shared` while open.
- `live_line`: what the hub says of the game's audio, from the
  `LiveStatus` and the voice count of the latest observation.
- `hub_opens` and `hub_button`: a hub button that opens or brings forward
  a window, and one whose failure shows in the hub's status line, through
  `DocumentDeck::on_open_window` and `DocumentDeck::on_hub_button`.

## Flow

1. `create_gui` loads `package://acacia-audio/audio.html`, attaches the
   deck and binds the hub buttons. The create buttons pass the typed name
   and a template (`event::event_template`, `event::snapshot_template`) to
   `DocumentDeck::create_and_open`.
2. The asset browser opens one of the five document types in this window
   (`on_asset_opened`); the deck mounts its first panel.
3. Each `on_update` runs `DocumentDeck::update`, then `LiveLink::update`
   and writes `live_line` into the hub's live element.
4. `save_changes` saves through the deck; `on_closed` drops the live link
   and detaches the deck.

## Invariants and decisions

1. This crate holds the hub only. Each window belongs to the sibling
   crate that owns its part; a hub button names the window type and opens
   it or brings it forward.
2. `register` adds nothing: the window registers through
   `#[editor_window]` and `package_asset!` when the crate is linked, and
   each sibling crate registers its own panels and checks.
3. Without `graph` the Audio Graph buttons still exist and say that audio
   graphs need an editor built with the Graph package, since audio graphs
   import only with it.
4. Every panel id is unique, and every panel document carries the deck's
   chrome (`CHROME_ACTIONS`), its landmark and its action elements. A
   panel document has exactly one owner among the package's
   `editor_crates`.
5. Every document type the hub serves has its own panel before the Source
   panel, and a save check. Every refused document in
   `testdata/audio-refused` is refused by the save checks, and every
   checked data type has a refused document there;
   `crates/acacia-audio-import/src/tests/document/refusal_parity.rs` holds
   the importer and loader to the same documents.
6. On Linux, `build.rs` exports the `acacia_*` symbols of test binaries,
   so the managed windows of the integration tests resolve
   `[DllImport("acacia_ffi")]` in process.

## Dependencies

- Always: `acacia-editor-protocol`. `shell` adds the six sibling audio
  editor crates with their `shell`, `acacia-editor-rs` and
  `acacia-script-rs`; `graph` adds `acacia-graph-editor` (`host`) and
  `acacia-graph`; `timeline` adds `acacia-timeline-editor`.
  `acacia-editor-build` builds the assets.
- Must not depend on `acacia-editor-app` (`nothing_depends_on_the_editor_app`
  in `crates/acacia-dev-policy/tests/integration/dependency_contract.rs`);
  the tests and `audio-live` take it, with `acacia-paths`, as dev-dependencies.
- No sibling audio editor crate may depend on this one, which would be a
  cycle.
- Dependent: `acacia-editor-app`, with `editor-package-acacia-audio`.

## Features

- `shell` (default): the window and the sibling crates.
- `runtime`: forwards `acacia-audio-session-editor/runtime`, which
  registers the audio package's Play start; the integration row turns it
  on.
- `graph`: the Audio Graph buttons and window, and the graph tests. The
  acacia-graph package turns it on in the editor app through its
  `editor_app_feature_entries`.
- `timeline`: the Audio track of the scene timeline in the tests, through
  `acacia-audio-media-editor/timeline` and `acacia-timeline-editor`.
- `benchmarks`: `shell`, for the `audio-live` example.

## Testing

- `src/tests/`: the registry rules above, with every sibling crate's
  `register` and no editor.
- `tests/integration/` (`shell`) runs the editor app's window frontend
  with every audio editor crate: `audio_documents` (created, edited,
  saved, undone and refused through the host routes, with the paired flow
  holding the Rust window and a CoreClr window,
  `tests/integration/audio/audio_documents/documents_window.cs`, to the
  same behavior), `audio_editor`, `audio_live`, `audio_preview`, and one
  `audio_authoring` module per sibling part. `audio_qualification`
  (`graph`) runs the whole workflow in one project and one session. The
  mixer console tests derive expected fader values from the mounted track
  and thumb geometry and check that Apply records one undo step.
- Steps: `breadth.acacia-audio-workspace-editor`,
  `breadth.acacia-audio-workspace-editor.doc`,
  `breadth.acacia-audio-workspace-editor.integration` (all but
  `audio_authoring`), `breadth.acacia-audio-workspace-editor.audio-content`,
  `breadth.acacia-audio-workspace-editor.audio-mixer`,
  `breadth.acacia-audio-workspace-editor.audio-spatial`,
  `breadth.acacia-audio-workspace-editor.audio-tools`,
  `editor.audio-qualification`, `formal.reachability.benchmark-workloads`.
  The integration rows need the import worker and managed editor fixture
  and a .NET toolchain. Spatial gizmo assertions use the palette from
  `acacia-editor-theme`.
- The `audio-live` example measures the hub's live line and frame and
  Stop latency on a quiet host; it is the editor-audio-live entry of
  `benchmarks.toml`. `audio_live` compiles the example as a module and
  shares its fixture and inspection backend.

## Entry points

- `#[editor_window]` on `AudioWindow` and `package_asset!("audio.html")`,
  which register through `linkme` in `acacia-script-rs`.
- `register`, called from `crates/acacia-editor-app/src/package_editors.rs`
  with `editor-package-acacia-audio`; it adds nothing.
- `build.rs` compiles `editor-assets/` with `shell`.
