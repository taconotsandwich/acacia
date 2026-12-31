# acacia-audio-import

The audio importers: audio files as clips, and the audio documents of
`.acaciadata` (events, snapshots, state groups, surface materials,
conversion profiles, language variants, MIDI samplers and reflection
settings) checked and baked with their runtime types.

Package: `acacia-audio`. Zone: tooling.

## Responsibilities

- Turns a source audio file into the engine's imported clip: a header
  written by `write_imported_audio_header` over the source's encoded bytes,
  or over bytes converted by an `AudioConversionProfile`.
- Parses each audio document from its TOML source into the runtime type,
  validates it with that type's own checks, rewrites its asset
  references to ids and writes it with `write_typed_acaciadata`.
- Holds no schema or validation of its own: every rule comes from
  `acacia-audio-event-model`, `acacia-audio-mixer` and
  `acacia-audio-spatial`, so import and the runtime loaders agree.
- Never ships in a game; `acacia-import` links it for import workers.

## Layout

| Module | Responsibility |
|---|---|
| `audio_importer` | `AudioImporter`, its settings (`AudioImportSettings`, `audio_import_settings_schema`, `DEFAULT_STREAMING_THRESHOLD_SECONDS`), format probing, ambisonic and load-type choice |
| `src/audio_importer/convert.rs`, `src/audio_importer/encode.rs`, `src/audio_importer/resample.rs`, `src/audio_importer/qoa.rs` | Profile conversion: decode with the runtime decoders, fit channels and rate, encode to WAV, FLAC, Opus or QOA |
| `document` | `DocumentImporter<T>` over the `AudioDocument` trait, one per document type; field spans for errors; the nesting and started-event checks |

## Key types

- `AudioImporter`: the built-in importer for `wav`, `ogg`, `flac`,
  `opus`, `qoa` and `mp3` sources.
- `DocumentImporter<T>`: a `TypedDataImporter` for one runtime document
  type `T`.
- `AudioDocument`: what importing needs of a document beyond serde: the
  `Asset` the runtime loads it as, and
  `check`, `check_nesting`, `check_started`, `references_mut`.

## Flow

1. A clip's `analyze` adds the named conversion profile as a source
   input, so editing the profile reimports the clip. `execute` probes the
   source, optionally converts it, picks buffer or streaming by duration
   against `streaming_threshold_seconds` unless the setting forces one,
   resolves the ambisonic format, and writes the header and data.
2. A document's `analyze` reads and validates it, resolves its references
   as dependencies and runs `validate_nesting` over the project's event
   sources; the sources of nested events become inputs, so an edit to
   any of them reimports it. `execute` checks the events it starts as
   they imported (`validate_event_targets`, `validate_child_overrides`),
   replaces each reference with its asset id and writes the typed value.

## Invariants and decisions

1. Documents deserialize from the source text, not a generic value, so a
   parse or validation failure names the field and its span.
2. An event is read back with `AudioEventLoader`, the loader the runtime
   uses, so anything that imports also loads.
3. Conversion writes reproducible bytes: Opus pages use the fixed
   `OGG_SERIAL`, and Vorbis and MP3, which have no reproducible encoder,
   are refused as conversion targets.
4. Ambisonic sources must have four channels; `auto` reads `_ambix` or
   `_fuma` from the file stem.
5. A source must declare its frame count; empty or unknown sources are
   refused.

## Dependencies

- `acacia-audio-codec` with every decoder (probing, decoding, header and
  QOA tables), `acacia-audio-core`, `acacia-audio-event-model`,
  `acacia-audio-mixer` (snapshots), `acacia-audio-spatial`;
  `acacia-asset`, `acacia-binary` and `acacia-loader` with `authoring`,
  `acacia-import-core`, `acacia-core`. External encoders: `hound`,
  `flacenc`, `ogg`, `ropus`.
- Dependent: `acacia-import`, through its `dep:acacia-audio-import`
  feature entry.

## Testing

- Unit tests in `src/tests/`: `audio_importer` (formats, load types,
  conversion, ambisonics) with `tests/fixtures/tone.ogg` and
  `tests/fixtures/tone.qoa`; `document` (children, language, nesting,
  project imports, targets) runs imported documents through
  `AudioState` and `AudioEvents`.
- `refusal_parity` imports and loads every document in
  `testdata/audio-refused`, the ones the audio editor's save checks
  refuse; each must fail both.
- Step: `breadth.acacia-audio-import`.

## Entry points

- `register`: adds `AudioImporter` and the document importers to an
  `ImporterRegistry`; called by `acacia-import` from
  `crates/acacia-import/src/worker/builtins/packages.rs`.
