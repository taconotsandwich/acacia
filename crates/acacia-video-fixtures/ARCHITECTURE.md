# acacia-video-fixtures

The evidence every video decode backend is judged by: a generator binary
that writes the committed AV1 fixture matrix, its rav1d references and the
importer's author media, and a library that runs the backend-neutral
conformance suite over them.

Package: `acacia-video`. Zone: dev.

## Responsibilities

- The library (`src/lib.rs`, one public module `conformance`) owns how a
  backend is judged: the fixture catalog, the stored reference format,
  per-backend tolerances and the verdicts. Its code uses only
  `acacia-video`, so a backend in another crate runs the same suite.
- The binary (`src/main.rs`, feature `generator`) owns how fixtures are
  made: it encodes with linked FFmpeg, records rav1d references and by
  default writes them with `manifest.json` into
  `crates/acacia-video/src/decode/fixtures/`.
- Holds no fixture bytes of its own: the media and references live
  beside the decoder in `acacia-video` and are reached from there.

## Layout

| Module | Responsibility |
|---|---|
| `conformance` | `ConformanceFixture`, `ConformanceVerdict`, `BackendTolerance` and `BACKEND_TOLERANCES`, `RAV1D_BACKEND_NAME`, `REFERENCE_COMPRESSION`; the library's only module |
| `conformance::catalog` | `committed_fixtures`: every committed WebM with its reference, or as a fixture that must be refused |
| `conformance::suite` | `ConformanceSuite`, `run_every_backend`, `BackendRun`, `record_rav1d_reference`; forced opening, draining, order and sample comparison |
| `conformance::reference` | The `ACVREF01` reference encoding: predictive residuals, run-length coded, with a bounded decoder |
| `spec`, `author_media_spec` | `FixtureSpec` with `VideoSpec`, `AudioSpec`, `Mutation`, `Prediction`: `checked_in_specs` and `large_specs`; `AuthorMediaSpec` and `author_media_specs` |
| `generate`, `video`, `audio` | `generate_all` muxes each spec to WebM through `ffmpeg-next`; libsvtav1 behind `SerializedVideoEncoder` and libopus encoders; post-mux mutations |
| `ebml`, `av1` | Matroska rewriting (display geometry) and packet payload ranges; OBU parsing that places the damage mutation inside coded tile data |
| `author` | Author media made by running the `ffmpeg` executable, with the recorded command line |
| `reference` | Writes `references/*.acvr` through `record_rav1d_reference` over `default_registry` |
| `manifest`, `manifest::preserve` | `write_manifest` (`MANIFEST_FILE`, `ProfileSet`); `PreservedEntries` keeps declined fixtures' earlier entries |
| `capability` | `FfmpegRequirements`, `LinkedFfmpegCapabilities`, `ExecutableFfmpegCapabilities`, `regeneration_summary` |

## Key types

- `ConformanceFixture`: media, the `DecodeRequest` that probes it and
  what a conforming decoder owes it: agreement with stored reference
  bytes, or refusal (`ConformanceFixture::rejecting`).
- `ConformanceSuite`: judges one backend, named as a string, against one
  fixture through a `BackendRegistry` and a tolerance table, returning a
  `ConformanceVerdict` (`Passed`, `Rejected`, `Declined`, `Absent`,
  `Failed`).
- `BackendRun`: every verdict of one backend, with
  `measured_max_delta`, the number a tolerance is derived from, and
  `not_run_reason`.

## Flow

1. Generation (`acacia-video-fixtures [--output DIR]`): for each
   `FixtureSpec` whose `FfmpegRequirements` the linked FFmpeg meets,
   `generate_all` encodes, muxes and applies any mutation; a spec it
   cannot meet becomes an `AbsentFixture` with a named reason.
2. `reference::generate_all` decodes each reference-bearing fixture with
   rav1d forced and writes its `.acvr`; `author::generate_all` runs the
   `ffmpeg` executable for each `AuthorMediaSpec` it can meet.
3. `write_manifest` records hashes, encoder controls, FFmpeg versions,
   absences and the on-demand `--large` profiles.
4. Judging: `run_every_backend` walks `BackendId::ALL`; for each fixture
   `ConformanceSuite::run` forces the backend through
   `BackendRegistry::with_policy`, drains the decoder, checks that the end
   of stream stays ended, then checks the frame count, presentation order,
   timestamps, geometry and every plane sample against the reference
   within the backend's tolerance.

## Invariants and decisions

1. References are rav1d's own output, recorded by the generator in the
   same run that writes the media; none is assembled by hand. rav1d is
   the reference because every other backend degrades to it.
2. A tolerance exists only after a backend measured it:
   `BACKEND_TOLERANCES` pairs each value with its derivation, a backend
   with no entry or an empty derivation fails every reference row, and
   rav1d must hold zero.
3. No silent pass: every backend in `BackendId::ALL` gets a row. A
   backend not compiled in, or one declining for lack of a device or by
   policy (`Unsupported::NoDeviceSupport`, `Unsupported::Disabled`), is
   `Absent` with a reason, never credited with a refusal.
4. Refusal is evidence: `oversized_metadata.webm`, `truncated.webm` and
   `damaged.webm` must be refused, and a backend that decodes frames from
   them fails. A decoder that passes `MAX_FIXTURE_FRAMES` without ending
   fails rather than hanging the harness.
5. A host missing an encoder, decoder or muxer declines the fixture with
   the missing component named; encoders are found by name, so no other
   one stands in. A declined file keeps its earlier manifest entry, and
   generation fails if the file differs from that entry's SHA-256.
6. `--large` requires `--output`, so 1080p and 4K media never enter the
   repository; without libsvtav1 it exits with `UNAVAILABLE_EXIT_CODE`
   (77), which the `acacia-video` stress test reports as a skip.
7. The committed media is included from `acacia-video` with
   `include_bytes!`, so one manifest stays authoritative for both crates.
   The binary's `sha256` is compiled from
   `crates/acacia-video/src/tests/decode/av1/sha256.rs` so the runtime
   gains no hashing dependency.
8. The generator runs on a 2 MiB worker thread, since native codec work
   exceeds the default Windows main-thread stack.

## Dependencies

- `acacia-video` (default features off) for the decode contract,
  registry, sources and rav1d; `serde_json` to read an existing manifest.
  `generator` adds `ffmpeg-next` and `acacia-video-ffmpeg`
  (`SerializedVideoEncoder`).
- Dependents: `acacia-video-vulkan` and `acacia-video-videotoolbox` take
  the library as a dev-dependency without `generator`;
  `crates/acacia-video/src/tests/stream/stress_soak/` runs the binary
  with `--large`.

## Features

- `generator` (default): the binary and its FFmpeg dependencies. Without
  it only the `conformance` library builds, which is how backend crates
  and `video.decode-conformance` use it.

## Testing

- `src/tests/conformance/`: `committed` runs the suite over the committed
  media and prints one row per backend; `scripted` drives it with a
  decoder whose output the test writes, so a suite that only passes is
  caught.
- `src/tests/` (binary): regenerates the checked-in specs and author
  media into a temporary directory and inspects them (`inspect`,
  `author_inspect`), checks committed author media against the manifest,
  and simulates capability gaps (`committed`); `capability`, `ebml` and
  `manifest::preserve` have tests of their own.
- `tests/integration/main.rs`: asks a pinned Chrome for Testing
  (`ACACIA_CHROME_FOR_TESTING_PATH`, through
  `acacia-browser-test-support`) whether WebCodecs decodes the
  guaranteed profile; without it the test prints a not-run row.
- Steps: `breadth.acacia-video-fixtures` (needs `chrome-for-testing` and
  holds the `acacia-video-fixtures-bin` lane), `video.fixture-generator`
  (builds the binary before `video.playback-core`),
  `video.decode-conformance` (`conformance::tests::` without default
  features).

## Entry points

- The `acacia-video-fixtures` binary: `--output DIR`, `--large`, `--help`.
- The `conformance` library: `committed_fixtures`, `run_every_backend`,
  `ConformanceSuite`, `BACKEND_TOLERANCES`, `record_rav1d_reference`.
