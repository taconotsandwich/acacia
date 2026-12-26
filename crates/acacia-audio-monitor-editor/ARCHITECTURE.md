# acacia-audio-monitor-editor

The audio editor's windows on a running game: the profiler, analysis,
voice graph and capture views over the session's live link, and the
Remote Audio window that plays edits on a game the editor did not start
and saves the ones kept into the project.

Package: `acacia-audio`. Zone: tooling.

## Responsibilities

- Owns the `acacia-audio.profiler`, `acacia-audio.analysis`,
  `acacia-audio.voice-graph`, `acacia-audio.capture` and
  `acacia-audio.remote` windows and the documents they load.
- Turns what a game reports into text; holds no connection code. The live
  link (`LiveLink`, `LiveClient`, `LiveObservation`) is
  `acacia-audio-session-editor`'s, and remote saves reuse the mixer plans
  of `acacia-audio-mixer-editor`.
- Writes project files only from the Remote Audio window, through
  `DocumentSession` and one `UndoGroup` per save.

## Layout

| Module | Responsibility |
|---|---|
| `live::views` | `LiveSource` (implemented by `LiveLink` and `LiveClient`), `Refresh` and `Shown` (bounded redraws), `status_line`, `mix_edit`, `LiveSourceError`, `PresentError` |
| `live::views::profiler` | `AudioProfilerWindow` over `ProfilerView`: voices, events, buses, effect cost, memory, banks, starvation, one followed object |
| `live::views::analysis` | `AudioAnalysisWindow` over `AnalysisView`: spectrum, loudness, peak and RMS of a bus, or of a clip file read by `ClipReading`; `SpectrumAnalysisError` |
| `live::views::voice_graph` | `AudioVoiceGraphWindow` over `VoiceGraphView`: each voice's contribution, HDR windows, room routes; opens `ZoneQueryDebuggerWindow` for a listener; `VoiceGraphQueryError` |
| `live::views::recording` | `AudioCaptureWindow` over `RecordingView`: start and stop a game's command capture, take looks, open a recording and replay it (`Reading`, `Pass`); `RecordingError` |
| `remote` | `AudioRemoteWindow` and `RemoteSession`; `controls` lists what can be played, `mapping` maps an edit to a `RemoteTarget`, `changes` and `authored` say how a kept change stands, `save` writes them; `RemoteMixError` |
| `workloads` | Fixed `ProfilerWorkload` and `AnalysisWorkload` for the benches; built with `benchmarks` or in tests, `#[doc(hidden)]` |
| `editor-assets/live/`, `editor-assets/remote/` | The window documents, compiled by `build.rs` |

## Key types

- `LiveSource`: what a view needs from the link (status, observation,
  send, command state), so tests can drive a view with a scripted link.
- `ProfilerView`, `AnalysisView`, `VoiceGraphView`, `RecordingView`: each
  view's model of plain functions; its window only writes the model's
  text to bindings.
- `RemoteSession`: one `LiveClient` connection at a time and the
  `RemoteChange` rows kept from it, which outlive the connection.
- `RemoteTarget` and `RemoteHome`: a place in the project (mixer settings
  or an asset) that a runtime edit can be saved to.
- `Standing`: how a kept change compares with its file (`Pending`,
  `Saved`, `Conflict`, `Blocked`).

## Flow

1. Each live window takes `LiveLink::shared` in `create_gui`; every
   `on_update` calls `update` on the link and feeds its view; when
   `Refresh::due` allows, it writes the view's text through `Shown`.
2. Remote Audio connects a `LiveClient` to an inspection endpoint and
   token. Playing a control builds an `AudioLiveEdit` from the newest
   report; once the game takes it, `map_edit` gives it a `RemoteTarget`
   and the session keeps a `RemoteChange` with the file's value as base.
3. Each update re-reads the target files (`Sources::texts`), works out
   every row's `Standing`, and marks the window unsaved while any is
   pending. Saving plans all chosen rows against the files as they
   stand and writes them in one undo group, or writes none.

## Invariants and decisions

1. A view redraws at most every `VIEW_REFRESH` and writes only bindings
   whose text changed; a remounted document gets everything again, and a
   window whose canvas has not mounted writes nothing and does not fail.
2. Slow work runs off the editor thread: `ClipReading` reads a clip file
   and the recording replay renders on threads of their own, and views
   only read their latest result through a `Mailbox`.
3. A recording of looks never replays. A capture is `Exact` only when
   every replay gives the same `Pass` fingerprint.
4. A control's key is matched against the newest report and its handles
   are taken from there; no bus id, voice, effect slot or event handle is
   kept, since none outlives the run that handed it out.
5. A change is kept only after the game accepts it. Its standing is
   computed from the file each time, so undo and redo move it without
   bookkeeping; a save that cannot apply one chosen row writes nothing.
6. Recordings live under `acacia_paths::PROJECT_MACHINE_LOCAL_DIR` in
   `audio_captures`, the folder the Play capture of
   `acacia-audio-session-editor` writes to.

## Dependencies

- `acacia-audio-session-editor` (live link, document sessions, mixer
  catalog), `acacia-audio-mixer-editor` (mixer plans and parameter
  places), `acacia-audio` with `analysis`, `acacia-audio-mixer`,
  `acacia-audio-mixer-control`, `acacia-inspection` with `remote`,
  `acacia-zone-editor` (zone query debugger), `acacia-app`,
  `acacia-loader`, `acacia-paths`, `acacia-editor-rs`,
  `acacia-editor-protocol`, `acacia-script-rs`, `acacia-ui-api`, `serde`,
  `serde_json`, `thiserror`, `toml`. `acacia-editor-build` builds the assets.
- Must not depend on `acacia-editor-app` (`nothing_depends_on_the_editor_app`
  in `crates/acacia-dev-policy/tests/integration/dependency_contract.rs`)
  or `acacia-audio-workspace-editor` (a cycle).
- Dependents: `acacia-audio-workspace-editor` (its hub opens every
  window) and `acacia-editor-app`.

## Features

- `shell` (default): every module and dependency above; without it the
  crate is an empty `register`.
- `benchmarks`: `shell` plus the `workloads` module the benches run.

## Testing

- `src/tests/live/views/` drives each view against a real game over a
  real socket (`testing.rs`: `Game`) and against a scripted link;
  `src/tests/remote.rs` and `src/tests/remote/places.rs` play and save
  remote changes against `RemoteInspectionServer` over loopback, and
  `src/tests/remote/window.rs` connects the remote window there.
- `benches/live_profiler.rs` and `benches/analysis_draw.rs` count
  instructions; `benchmarks.toml` declares them as audio-editor-profiler
  and audio-editor-analysis.
- Steps: `breadth.acacia-audio-monitor-editor`,
  `breadth.acacia-audio-monitor-editor.doc`,
  `formal.reachability.benchmark-workloads`; the windows in a running
  editor run in `breadth.acacia-audio-workspace-editor.audio-spatial`
  (`audio_authoring::audio_monitor::`) and
  `breadth.acacia-audio-workspace-editor.audio-tools`
  (`audio_authoring::audio_remote::`).

## Entry points

- `register` adds nothing. Each window registers through
  `#[editor_window]`, and each document through `package_asset!`, by
  `linkme` in `acacia-script-rs` when the crate is linked; the call from
  `crates/acacia-editor-app/src/package_editors.rs` keeps it linked.
- The public window types, opened from the hub of
  `acacia-audio-workspace-editor`.
