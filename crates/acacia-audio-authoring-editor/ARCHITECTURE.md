# acacia-audio-authoring-editor

The audio content panels of the editor (events, snapshots, interactive
music, game syncs, delivery), each over one `.acaciadata` document or the
mixer settings, and the Audio Delivery, Audio Banks and Game Syncs windows.

Package: `acacia-audio`. Zone: tooling.

## Responsibilities

- Owns the panels of the event, snapshot, conversion profile and
  language documents, the delivery output panel of the mixer settings,
  and the document checks those data types must pass to save.
- Owns the `AudioDeliveryWindow`, `AudioBanksWindow` and
  `GameSyncWindow`, and the document templates (`event_template`,
  `snapshot_template`) the audio hub creates from.
- Holds no document host of its own: `DocumentSession`, `DocumentDeck`,
  `audio_panel!` and `document_check!` come from
  `acacia-audio-session-editor`, which mounts the panels.
- Decides nothing the runtime decides: validation, rule order and the
  engine's own checks answer for every edit it lets through.

## Layout

| Module | Responsibility |
|---|---|
| `event` | Event panels: `panel` (General), `instrument` with its edits in `instrument_edit` and `variants`, `switch`, `sequence`, `blend` (`blend_curve`), `virtualization`; the snapshot panel (`snapshot`, `BusVolumeParseError`); `fields` parses and prints table rows; `programmer` auditions a programmer instrument on its own engine and thread, answering its request with the clip bound in the panel; `references` checks what an event starts: nesting, child overrides, and whether a stinger or dialogue line names an event |
| `music` | Timeline, transitions, segment, playlist (`src/music/playlist/tree.rs`), transition matrix (`src/music/matrix/rows.rs`, `src/music/matrix/order.rs`) and stinger panels; `marker_strip` puts markers on the curve control; `timeline_rows` and `transition_rows` hold the row grammars |
| `sync` | Parameter, automation (`src/sync/curve.rs`), modulator (`modulator_form`) and concurrency panels; `manager` is the Game Syncs window over `catalog` (every sync of the project) and `names` (where documents hold each name) |
| `delivery` | The Audio Delivery window (`DeliveryTemplateError`); conversion profile, language, dialogue (`src/delivery/dialogue/resolver.rs`) and output (`src/delivery/output/engine.rs`, `src/delivery/output/plans.rs`) panels; `banks` is the Audio Banks window: content groups and their closures (`groups`, `ContentGroupError`), what loading one costs (`residency`, `BankResidencyError`) |
| `curve` | `PanelCurve`: the curve control of a mounted panel, publishing handle size and plot dimensions as CSS bindings |
| `editor-assets/` | One HTML document per panel or window, a folder per module |

## Key types

- `PanelRegistration` (from `acacia-audio-session-editor`): what each
  `audio_panel!` here registers: id, data type, document, `order` and
  actions. The lowest order shows first, so General opens an event.
- `PanelCurve<D>` over `PanelCurveDomain`: wraps the editor's
  `CurveEditor` for a panel; `BlendDomain`, `AutomationDomain` and
  `MarkerDomain` say what each axis means.
- `Residency`: the editor's own `AudioBanks`, loading a `GroupClosure`
  of the `DeliveryPlan` to measure it without a running game.
- `Audition`, `AuditionWorker`, `ProgrammerPreview`: one programmer
  audition, its thread, and the panel's handle that follows Play.
- `SyncEntry`: one game sync under one name across the project, as
  `catalog::index` lists them.

## Flow

1. `register` (with `shell`) adds every panel and document check of the
   four modules to the `EditorRegistry`.
2. A window holding a `DocumentDeck` (the Audio Delivery window here, the
   audio hub in `acacia-audio-workspace-editor`) opens a document;
   `panels_for` picks the panels of its `type` header.
3. An action reads the document into its definition, applies a plain
   edit function and stages the result through `edit_event`; a refused
   edit reports a `Diagnostic` and leaves the document as it was. Sync
   panels save at once through `write_event`, one undo step each.
4. On save the session runs every `DocumentCheck` of the data type; this
   crate's checks parse with the definitions' validation (`parse_valid`,
   `validate_nesting`) and resolve asset and bus references.
5. The Game Syncs window reads `ProjectDocuments`; a rename or scope
   change goes through `write_everywhere`, which stages and checks every
   event, state group and mixer edit, then writes them in one `UndoGroup`.
6. The Audio Banks window reads content groups from `acacia.toml` and
   the asset catalog, loads a group's closure into `Residency`, and
   shows what the playing game holds through `LiveLink`.

## Invariants and decisions

1. Documents and the mixer settings are the sources of truth. Panels
   read the session on every present and action; `GameSyncWindow` keeps
   no list of its own.
2. The runtime's rules decide what saves. Checks call the definitions'
   validation, the matrix panel words what `rule_for` answers, and
   output rows open on an engine with no output (`open_rows`) before the
   first edit reaches the file, since the settings journal does not
   check them. Taking a row out is not checked, so a refused row can go.
3. Edits are plain functions over a definition, so the tests call them
   without a window. One that fails changes nothing. The matrix panel
   keeps an edit the runtime would refuse pending and retries it with the
   next one, since a table often needs several fields to hold together.
4. A curve gesture is one write when it ends; a marker drag previews on
   the control, and Escape takes it back without writing.
5. Search and rename share one walk per kind of name (`names`), so they
   cannot differ; `visit_parameters` matches every instrument exhaustively.
   A rename checks every document before the first write and undoes its
   step if a write still fails, so no project holds a half-renamed sync.
6. An audition runs its engine on an `acacia-audio-audition` thread for
   exactly one audition; dropping `AuditionWorker` ends it, and Play
   taking the output ends it too. The dialogue resolver and output
   checks use engines with no output, so they need no device.
7. A content group is its labels; there is no bank file. A group asset
   that cannot load is a failure of the group, and the rest still load
   so every problem shows at once.
8. A panel is added by its own module and document; no shared list names
   them. Each panel document carries the deck's `CHROME_ACTIONS` elements.

## Dependencies

- Always `acacia-editor-protocol`; `acacia-editor-build` at build time.
- Under `shell`: `acacia-audio-session-editor` (document host, `catalog`,
  `live`, `output` previews), `acacia-audio-mixer-editor`
  (`event_group_problems`), `acacia-audio` with `authoring`,
  `acacia-audio-event-model`, `acacia-audio-mixer`, `acacia-audio-effects`
  (`CurveShape`), `acacia-app` and `acacia-loader` for the audition and
  rehearsal engines, `acacia-bindgen` (`AudioBusEntry`), `acacia-editor-rs`,
  `acacia-script-rs`, `acacia-ui-api`, `serde`, `thiserror`, `toml`. Tests
  use `acacia-audio-codec` for stream sources.
- Must not depend on `acacia-editor-app` (`nothing_depends_on_the_editor_app`
  in `crates/acacia-dev-policy/tests/integration/dependency_contract.rs`)
  or on `acacia-audio-workspace-editor` (a cycle).
- Dependents: `acacia-audio-workspace-editor`, whose hub opens these
  windows and uses the templates, and `acacia-editor-app`.

## Features

- `shell` (default): every module, window, panel and check, and the
  asset compile in `build.rs`. Without it the crate is an empty
  `register`. `acacia-audio-workspace-editor` turns it on with its own
  `shell`; the editor app takes the default.

## Testing

- `src/tests/` mirrors the modules and is included with `#[path]`;
  `initialize_editor_registry` in `src/lib.rs` installs the session
  editor's and this crate's registrations. Audition and music tests run
  engines on `PreviewOutput::Manual` with sound files in `tempfile`
  folders and wait with `acacia_benchmark_support::wait_until`;
  `src/tests/document_templates.rs` decodes and validates the templates.
- `editor` includes the session editor's `src/tests/editor.rs`: panels made
  from their registrations take actions on a linked editor's presentation,
  over a host serving fake assets (`src/tests/panels.rs` and the delivery
  and sync manager tests).
- Steps: `breadth.acacia-audio-authoring-editor`,
  `breadth.acacia-audio-authoring-editor.doc`; the running editor's panels
  and windows run in `editor.audio-qualification`,
  `breadth.acacia-audio-workspace-editor.audio-content` and
  `breadth.acacia-audio-workspace-editor.audio-spatial`.

## Entry points

- `register`, called from `crates/acacia-editor-app/src/package_editors.rs`
  under `editor-package-acacia-audio`.
- Windows `acacia-audio.delivery`, `acacia-audio.banks` and
  `acacia-audio.sync.game-syncs`, declared with `#[editor_window]`.
- `build.rs` compiles `editor-assets/` through
  `compile_package_editor_assets`; each file embeds its document with
  `package_asset!`.
