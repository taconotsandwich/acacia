# acacia-animation3d-import

The import worker's typed-data importers for 3D animation: they bake
authored `.acaciadata` clips, retarget maps, montages and motion
databases into the stored assets of `acacia-animation3d`.

Package: `acacia-animation3d`. Zone: tooling.

## Responsibilities

- Owns one `TypedDataImporter` per authored type: parse, validate,
  declare references, compile and write the output.
- Holds no asset format or compiler of its own: decoding, compiling,
  database building and encoding all call `acacia-animation-core` and
  `acacia-animation3d`.

## Layout

| Module | Responsibility |
|---|---|
| `animation_clip` | `acacia.animation3d.animationclip3d` (`acacia.animation_clip_3d`): tracks, morphs, root motion, tags, sync markers, compression, streaming segments |
| `retarget` | `acacia.animation3d.retargetmap`: compiles a `RetargetMapSource` against its two skeletons |
| `montage` | `acacia.animation3d.montage`: compiles a `MontageSource` against the durations of its clips |
| `motion_database` | `acacia.animation3d.motiondatabase`: loads skeleton, clips and retarget maps and runs `build_database` |

## Key types

- The four importer structs are private; `register` hands them to the
  worker as `Arc<dyn TypedDataImporter>` through `register_typed_data`.

## Flow

1. `references` reads the document and names every asset the bake
   reads, once each, by the field that first names it.
2. `execute` validates the document, reads those assets through
   `read_asset_dependency`, compiles, encodes with
   `acacia_animation3d::asset_codec` and writes one output through
   `write_single_output`; a streamed clip adds one `ClipSegment` output
   per segment.

## Invariants and decisions

1. Importers bake through the runtime's own compilers, loaders and codec;
   `imported_database_equals_a_direct_build_of_the_same_assets` holds
   this for motion databases.
2. `execute` reads only assets its `references` declared;
   `read_asset_dependency` refuses any other.
3. Clip documents are strict: unknown keys, an unknown schema, non-finite
   values, empty names and tags that end before they start are errors.
   Compression overrides that name bones need `skeleton`.
4. The motion database `action` carries `BUILDER_VERSION`, so a builder
   change bakes every database again; a clip that streams its curves is
   refused, since its segments are unknown before it is read.
5. A montage section cut past the end of its clip fails the import.

## Dependencies

- `acacia-animation-core`, `acacia-animation3d` (`authoring`),
  `acacia-import-core`, `acacia-asset`, `acacia-loader`, `acacia-core`,
  `acacia-curve`, `acacia-value`.
- Dependent: `acacia-import`, behind its `acacia-animation3d` feature.

## Testing

- `src/tests/`, a module per importer; `src/tests/test_support.rs` runs
  analyze and execute over a source on disk, with `tempfile` projects
  and `acacia-import-test-support`.
- Steps: `breadth.acacia-animation3d-import`.

## Entry points

- `register`, which `crates/acacia-import/src/worker/builtins/packages.rs`
  calls when the animation package is enabled.
