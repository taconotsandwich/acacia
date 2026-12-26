# acacia-audio-session-editor

The base every audio editor crate builds on: the document host that opens,
edits, checks and saves audio documents, the live link to the game's audio
in Play, the preview output, and the audio package's Play start.

Package: `acacia-audio`. Zone: tooling.

## Responsibilities

- Owns the document host (`document`): one session per open file, the deck
  a window shows it in, the panel and save-check registries, and typed
  calls to the editor routes the documents go through.
- Owns what the sibling crates share: the two live connections to a
  running game (`live`), project readers (`catalog`) and preview output.
- Holds no window: the sibling audio editor crates built on it hold them.

## Layout

| Module | Responsibility |
|---|---|
| `document` | `DocumentSession` (`src/document/session.rs`), `DocumentError` (`src/document/error.rs`), `DocumentDeck` and its chrome (`src/document/deck.rs`), `AudioPanel`, `FormAudioPanel`, `PanelError`, `PanelRegistration` and `audio_panel!` (`src/document/panel.rs`), `DocumentCheck`, `Diagnostic` and `document_check!` (`src/document/check.rs`). `host`: the typed editor routes (asset lookup, `read_bytes`, `write_bytes`, revisions, `edit_settings` with `FieldEdit`, `UndoGroup`, undo and redo). `src/document/stage.rs`: `document_table` and `merge_document` write only the keys an edit changed back into the source text. `src/document/source_panel.rs`: the Source panel of every audio data type, and the save checks of state groups, surface materials and conversion profiles |
| `catalog`, `output` | Data type ids (`EVENT_DATA_TYPE`, `SNAPSHOT_DATA_TYPE`, `STATE_GROUP_DATA_TYPE`, `MIXER_DATA_TYPE`); `CatalogError`, `project_documents`, `project_events`, `project_mixer`, `load_mixer`. `output`: `PreviewOutput`, `PreviewOutputError` and the session's choice of it; `follow_play`; `codec_of`, `load_single_clip`, `load_clip_into_bank` |
| `live`, `mailbox`, `workloads` | `LiveError`, `LiveLink` (`src/live/link.rs`) over the Play inspection routes; `LiveClient` (`src/live/client.rs`) over a remote inspection endpoint. `Mailbox`, a single-slot value a worker thread hands a view. `live_timing`, shared by the live tests and the `live_timing` example, the audio-editor-live entry of `benchmarks.toml` |
| `play`, `tween_preview` | `runtime`: the `PlayStart` of `acacia-audio` and `PlayCaptures`, the command capture host. `tweening`: the `TweenPreviewAdapter` that binds a node's audio voice volume or pitch |

## Key types

- `DocumentSession`: one open document: its `DocumentSource` (a typed
  `.acaciadata` asset or a project settings file), saved text, unsaved
  draft, the revision the draft was made against, and diagnostics.
- `DocumentDeck`: what a window has open and which panel shows it. It
  routes the chrome (`CHROME_ACTIONS`) and panel actions, syncs with the
  project each update and binds the hub buttons of the windows.
- `PanelRegistration`: one panel of one data type: UI document, landmark,
  order and handled actions. `panels_for` lists them, lowest order first.
- `DocumentCheck`: one save check of one data type, giving `Diagnostic`s.
- `LiveLink`: the session's shared handle on the game in Play;
  `LiveClient`: a connection to one remote inspection service. Both report
  `LiveStatus` and `LiveObservation` and track edits as `LiveCommandState`.

## Flow

1. A window calls `DocumentDeck::attach` from `create_gui` and opens an
   asset through the deck. `DocumentSession::open_asset` reads the bytes
   and the `type` header; the deck mounts the first panel of that type.
2. `DocumentSession::stage` runs a panel's edit on the decoded typed
   document; `merge_document` writes the changed keys into the draft.
3. `DocumentSession::save` runs every registered check of the data type.
   An error, or a revision that changed, refuses the save; otherwise
   `host::write_bytes` writes and imports the file as one undo step.
4. `DocumentDeck::update` runs each frame; after a project change it calls
   `DocumentSession::sync`: a file that changed under no draft reloads, one
   under a draft is a `SyncOutcome::Conflict` until the author reloads.
5. `LiveLink::update`, once a frame while Play runs and no more often than
   the inspection interval, asks for the Play inspection session and
   inspects the `acacia.audio` domain through the editor routes; `send`
   posts an `AudioLiveEdit` through the inspection command route.
6. In Play, the `start` of the package's `PlayStart` adds `AudioPlugin`
   and an `AudioLiveCaptureResource`. Each closed capture is written off the
   game's frame to the machine-local `audio_captures` folder, which the
   capture window of acacia-audio-monitor-editor reads.

## Invariants and decisions

1. The files stay the source of truth. Every write goes through the
   editor's journaled routes, so a save undoes, redoes and reimports like
   any edit. Assets change through their text; settings change only
   through `FieldEdit` lists, and each refuses the other's write.
2. A merge touches only the keys that changed: comments, key order,
   `[[array]]` sections and keys the type does not model survive, and
   `document_table` goes through the text serializer to keep `f32` precision.
3. Nothing overwrites silently: a file that changed under a draft stays
   in conflict, and saves are refused until `DocumentSession::reload`.
4. A save needs every `DocumentCheck` of the data type to pass. Checks
   decode as the importer does (`parse_valid`): an unknown asset reference
   is an error and an unknown bus a warning, since the event still imports.
   Editor, importer and loader refuse `testdata/audio-refused` alike.
5. Panels and checks register from the module that owns them, through
   the `EditorRegistry`; no shared list changes. Every data type has the
   Source panel at order 1000 as its last resort. A package document cannot
   link a shared component, so each panel document repeats the chrome.
6. Nothing here waits on the game. `LiveClient` works on its own thread;
   unanswered edits are bounded (`MAX_UNANSWERED`), an edit lost with a
   connection is never resent, and the game refuses an edit made against
   an audio runtime that has restarted. `LiveLink::shared` gives one link
   per session thread, which clears when Play returns to Edit.
7. The preview output is per session thread: `PreviewOutput::Manual`
   renders without a device and `PreviewOutput::Unavailable` stands in for
   a host without one, so tests never open a device.

## Dependencies

- Always: `acacia-app`, `acacia-audio`, `acacia-editor-protocol`,
  `acacia-paths`. `shell` adds `acacia-editor-rs`, `acacia-script-rs`,
  `acacia-ui-api`, `acacia-inspection` (`remote`), `acacia-loader`,
  `acacia-audio-codec`, `acacia-bindgen` (`audio_bus_gen`), `base64`,
  `thiserror`, `toml`, `toml_edit`, `uuid` and `acacia-audio` authoring and
  codec features. `runtime` adds `acacia-editor-runtime`, `acacia-ecs` and
  `tracing`; `tweening` adds `acacia-tween` and `acacia-tweening-editor`.
- Must not depend on `acacia-editor-app` (`nothing_depends_on_the_editor_app`
  in `crates/acacia-dev-policy/tests/integration/dependency_contract.rs`)
  or on any sibling audio editor crate, which would be a cycle.
- Dependents: every other audio editor crate, `acacia-editor-app` and
  `acacia-play-child` (`runtime`).

## Features

- `shell` (default): all but `play` and `tween_preview`; siblings turn it on.
- `runtime`: the Play start and capture host, as the package's
  `editor_runtime_crates` entry: `acacia-play-child` links it without
  `shell`; `acacia-editor-app` turns it on with `audio-editor-tests`.
- `tweening`: the tween preview binding; the editor app turns it on with
  the acacia-tweening package.
- `benchmarks`: `shell` and `acacia-benchmark-support`, for `live_timing`.

## Testing

- Unit tests in `src/tests/`: `document.rs` (merge), one file per document
  module under `document/` (`check`, `deck`, `host`, `panel`, `session`),
  `catalog.rs`, `output.rs`, `play.rs` (`runtime`; the capture host),
  `live.rs` and `live_peers.rs` (`LiveClient` against a
  `RemoteInspectionServer` and misbehaving peers), `live_transport.rs`
  (`LiveClient` over an `InspectionTransport`), `live_link.rs` (`LiveLink`).
- `src/tests/editor.rs` is the crate-level `tests` module: `Editor`, a
  `LinkedEditorSession` of the tests' declarations on a temporary project,
  over a host that answers the routes a test hands it and plays back its
  actions. `Editor::inside` runs a closure in an editor callback. With its
  panel window open, the presentation finds every element and keeps the
  text and binding writes, `with_host` lends panels a `PanelHost`, and
  `Assets` serves the asset routes. The authoring, mixer and media editor
  crates include the file with `#[path]`; `lib.rs` names this crate
  `acacia_audio_session_editor` in tests so its paths resolve here too.
- `tests/integration/`: `play` (`runtime`), `tween_preview` (`tweening`),
  and the ignored `live_play_child`, which needs a built Play child. Play
  fixtures publish an empty editor import manifest for their scratch projects.
- Steps: `breadth.acacia-audio-session-editor`,
  `breadth.acacia-audio-session-editor.doc`,
  `breadth.acacia-audio-session-editor.integration`, `editor.audio-live-play`
  (runs `live_play_child::a_live_edit_reaches_the_audio_of_a_real_play_child`
  by exact name), `formal.reachability.benchmark-workloads`.

## Entry points

- `register`: the Source panels and checks, the `PlayStart`, the tween
  adapter. Called from `crates/acacia-editor-app/src/package_editors.rs` and
  `crates/acacia-play-child/src/package_editors.rs`.
- `audio_panel!` and `document_check!`, which the sibling crates invoke.
- `build.rs` compiles `editor-assets/` with `shell`.
