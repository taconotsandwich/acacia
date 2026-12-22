# acacia-video-editor

The `acacia-video` package's editor half: the `<video>` authoring
fragment, the inspector rows and asset browser posters of a clip, the
project root Play approves, and the plugin the World View runs.

Package: `acacia-video`. Zone: tooling.

## Responsibilities

- Registers what the editor, its CLI and the play child need from the
  video package into an `EditorRegistry`, each half behind its feature.
- Previews author media through `acacia-video-ffmpeg`, which reads every
  format the importer accepts, not only what a player opens; the
  inspector rows are read-only metadata.
- Approves a filesystem root for `<video src>` only in development hosts:
  Play and the World View add the project directory to `VideoState`.

## Layout

| Module | Responsibility |
|---|---|
| `inspector` (`host`) | `VIDEO_ASSETS`, an `AssetKindProvider` whose `video_inspector_fields` probes the source with `probe_path` |
| `thumbnails` (`host`) | `VIDEO_POSTERS`, a `ThumbnailDecoder` that decodes the first frame with `poster_frame_from_path` |
| `play` (`runtime`) | A `PlaySetupHook` that calls `acacia_video::engine::video_allow_filesystem_root` with the project root |
| `world_view` (`world-view`) | `VIDEO_APP`, a `WorldViewAppStage` adding `VideoPlugin`; a `WorldViewExtensionProvider` whose `set_project_root` approves the root |

## Key types

- `register`: the crate's one entry; it always registers
  `video_authoring_fragment` with `acacia-ui-authoring` and adds each
  feature's entries.

## Invariants and decisions

1. A clip is claimed by kind `acacia.video.videoclip` or, before the
   asset database stamps the kind, by an extension in
   `IMPORTABLE_VIDEO_EXTENSIONS`; GIF is among them because the importer
   turns it into a clip.
2. The inspector claims `AssetKindClaim::Nothing`: a video source is no
   `.acaciadata` document, so no field edit routes here; every row is
   read-only.
3. Approving a root is a no-op when the app has no `VideoState`. A
   shipped player approves none; that default lives in `acacia-video`.

## Dependencies

- `acacia-video` (`authoring`), `acacia-editor-protocol`,
  `acacia-ui-authoring`, `acacia-app`, `acacia-editor-play`; `host` adds
  `acacia-editor`, `acacia-video-ffmpeg` and `image`; `runtime` adds
  `acacia-editor-runtime`; `world-view` adds `acacia-editor-host` and the
  `ui` and `audio` features of `acacia-video`.
- Dependents: `acacia-editor-app` (`host`, `world-view`),
  `acacia-editor-cli` (`host`), `acacia-play-child` (`runtime`); each
  calls `register` from its `package_editors` module.

## Features

- `host`: the inspector rows and posters, for the editor and its CLI.
- `runtime`: the Play setup hook, for the play child.
- `world-view`: the World View plugin and project root, for the editor.

## Testing

- `src/tests/` holds one module per feature module; the inspector and
  thumbnail tests encode small GIFs with `image` and decode them through
  FFmpeg.
- Step: `breadth.acacia-video-editor`, which
  `crates/acacia-dev-catalog/src/rows/breadth/policy.tsv` runs with
  `runtime,host,world-view`.

## Entry points

- `register`, called by `acacia-editor-app`, `acacia-editor-cli` and
  `acacia-play-child`.
- `add_ui_plugin`, the World View stage's `apply`.
