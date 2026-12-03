# acacia-video-import

The video importer: it judges author media against source ceilings and
the engine's playable profile, then publishes either the source bytes or
a transcode into that profile as a `VideoClip` artifact.

Package: `acacia-video`. Zone: tooling.

## Responsibilities

- Owns `VideoImporter`, its settings contract (`VideoImportSettings`,
  `VIDEO_IMPORT_SETTINGS_V1`), the source ceilings (`VideoLimits`) and
  the import worker's request hooks for video.
- Leaves every FFmpeg operation (inspection, profile reading, validation,
  transcoding) to `acacia-video-ffmpeg`, and every runtime-playability
  question to `acacia-video`'s terminal backend, `Av1Backend`.
- Registers `acacia-video`'s authoring fragment with
  `acacia-ui-authoring` when the importer is registered.
- Holds no unsafe code (`#![forbid(unsafe_code)]`).

## Layout

| Module | Responsibility |
|---|---|
| `video_importer` | `VideoImporter`: the `Importer` impl, the preserve-or-transcode decision (`should_transcode`), the profile refusals, copy and transcode paths |
| `video_importer::output` | `PendingVideoOutput`: hidden sibling files, `wrap_transcoded` with `canonical_video_artifact_header_v1`, publication by `acacia_paths::durable_fs::rename` |
| `video_importer::runtime_profile` | `validate`: opens the file with `Av1Backend`, refuses soundtracks the player cannot route, decodes the first frame or every frame |
| `video_importer::work_control` | `WorkControl`: cancellation, the import deadline, stage progress |
| `video_import_settings` | `VideoImportSettings`, `VideoImportMode`, `VideoValidation`, `video_import_settings_schema`, `decode_video_settings` |
| `video_limits` | `VideoLimits`, `VideoLimit`, `VideoLimitExceeded`; defaults from `acacia_video::decode::limits` |
| `video_work` | `timeout` and `cleanup` for the worker hook; the temporary sibling paths |

## Key types

- `VideoImporter`: importer `video` at `ImportStage::Source` over
  `IMPORTABLE_VIDEO_EXTENSIONS`; its algorithm version
  `v1-profile-1-settings-1-artifact-1` names the importer, transcode
  profile, settings and artifact contracts.
- `VideoImportSettings`: the mode (`auto`, `preserve`, `transcode`), the
  validation depth (`full`, `header`), the time budget
  (`max_import_seconds`, zero for none), the profile refusal switch,
  `keep_audio`, and separate source ceilings and output ceilings.
- `VideoLimits`: ten ceilings on what a container states; `check`
  reports the first one exceeded, most specific first.

## Flow

`VideoImporter::execute` runs these stages, checking cancellation and the
deadline between each and reporting each as progress:

1. Probing: `acacia_video_ffmpeg::inspect_path` reads the header claims,
   and `VideoLimits::check` refuses on them.
2. Profile: for AV1 when the mode cares,
   `acacia_video_ffmpeg::inspect_video_profile_path` reads the pixel
   format.
3. Decision: `preserve` never transcodes and `transcode` always does;
   `auto` transcodes when the codec or soundtrack is not playable, the
   AV1 profile is not 8-bit 4:2:0, or the picture exceeds an output
   ceiling. When the profile matters, a source about to be preserved
   passes `runtime_profile::validate` first; in `auto` a
   `VideoError::Unsupported` there switches to transcoding.
4. Copy (no transcode): with the profile refusal on, a non-canonical pixel format
   or a profile the terminal backend's `probe` declines is refused. With
   `full` validation, a full rav1d decode (profile refusal on) and
   `acacia_video_ffmpeg::validate_path_with_deadline` run; then a copy.
5. Transcode: `acacia_video_ffmpeg::transcode_path` writes the canonical
   media with frame progress and an interrupt
   (`ImportProgressInterrupt`), `runtime_profile::validate` decodes all
   of it, and `wrap_transcoded` writes the artifact.
6. Publishing renames the hidden file onto the output and returns one
   `VideoClip` result.

## Invariants and decisions

1. Playability is asked of `BackendRegistry::terminal`, never of
   `BackendRegistry::open`: a source only a hardware backend accepts
   would import on one machine and fail on the rest. `runtime_profile`
   opens `Av1Backend` itself, so no hardware or forced backend changes
   what is accepted.
2. Limits judge what the header states, before anything is decoded, so a
   file claiming an enormous picture is refused without allocating for it.
3. Nothing partial is published: work goes to hidden siblings of the
   output that `PendingVideoOutput` removes on drop, publication is one
   durable rename, and `video_work::cleanup` after a worker exits removes
   only those siblings, never a published artifact.
4. An expired budget is reported as exceeding `max_import_seconds`,
   naming the stage, rather than as a generic interruption.
5. A published soundtrack is one the player streams: `runtime_profile`
   refuses a soundtrack with other than one or two channels.
6. A compile-time assertion holds `acacia_video_ffmpeg::PROFILE_VERSION`
   at the value the algorithm version names, so a transcode profile
   change also raises the algorithm version.
7. Settings are checked against the schema in both `analyze` and
   `execute`, so the editor reports bad settings before an import runs;
   unknown keys are refused.

## Dependencies

- `acacia-video` (`audio`, `authoring`), `acacia-video-ffmpeg`,
  `acacia-asset` and `acacia-import-core` (importer and worker hook
  contracts), `acacia-binary` (settings decoding), `acacia-paths`,
  `acacia-ui-authoring`, `acacia-core`, `serde`.
- `quality.engine-copyleft` (`just deps copyleft`) bans `ffmpeg-next`,
  which this crate reaches through `acacia-video-ffmpeg`, from the graphs
  of `acacia`, `acacia-runtime` and `acacia-runtime-cdylib`, so none of
  them may depend on this crate.
- Dependents: `acacia-import` (its `acacia-video` feature) and
  `acacia-acceptance`.

## Features

- `import-worker-fixtures`: `WorkControl` parks the worker at the stage
  named in the source's sibling file with the `block-stage` extension,
  after writing its process id to an `entered` sibling. The feature of
  the same name in `acacia-import` turns it on for supervisor tests such
  as `crates/acacia-acceptance/tests/integration/import_video_supervisor.rs`.

## Testing

- `src/tests/video_importer/`: modes, budgets, refusals and publication
  (`mod.rs`), every author source the fixtures crate generates
  (`author_media`), cancellation, progress, and each soundtrack layout
  in every mode, with the published clip played through a
  `PlaybackSession` and `acacia-audio` (`runtime_profile`).
- `src/tests/video_limits/` and `src/tests/video_import_settings/` cover
  the ceilings and the schema.
- Media comes from `crates/acacia-video/src/decode/fixtures/` and its
  `manifest.json`; requests come from `acacia-import-test-support`.
- Steps: `breadth.acacia-video-import`, `video.importer`
  (`video_importer::tests::`).

## Entry points

- `register` adds `VideoImporter` to an `ImporterRegistry`;
  `register_worker_request_hooks` installs the `video` timeout and
  cleanup. `acacia-import` calls both from
  `crates/acacia-import/src/worker/builtins/packages.rs` when the
  `acacia-video` package is enabled.
