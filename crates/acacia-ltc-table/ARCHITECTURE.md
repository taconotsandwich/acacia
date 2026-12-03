# acacia-ltc-table

The repository tool behind `just generate ltc-table`: it fits the
linearly transformed cosine (LTC) table that the PBR shaders shade rect
and disc lights with, and writes it as Rust constants into
`acacia-light3d`.

Package: none. Zone: dev.

## Responsibilities

- Fits a 64 x 64 table over view angle (rows) and perceptual roughness
  (columns) as two RGBA half-float layers: the normalized inverse LTC
  matrix, then the GGX directional albedo, its Schlick Fresnel part and
  the horizon-clipped sphere-cap form factor.
- Writes `crates/acacia-light3d/src/lighting_lookup/ltc/block_*.rs`,
  which `crates/acacia-light3d/src/lighting_lookup/ltc.rs` includes as
  `CHANNELS`. Prints the SHA-256 of the bytes and the fit error per
  `Region` of entries the shaders read.

## Layout

| Module | Responsibility |
|---|---|
| `src/main.rs` | Binary entry: clears the `cargo run` environment and runs `ltc_table` |
| `ltc` | `ltc_table`: fit, encode to half floats, write the blocks, report digest and fit error |
| `ltc::table` | `fit_table` and `fit_entry`: the per-entry fit, roughness columns on threads |
| `ltc::ggx`, `ltc::lobe` | The GGX lobe being fitted and the `Lobe` fitted to it, with its error measures |
| `ltc::nelder_mead`, `ltc::sphere`, `ltc::math` | Downhill simplex `minimize`; `clipped_cap`; f64 math with its own `sin_cos`, `atan` and `acos` |

## Key types

- `Table`: one `Entry` per cell plus the sphere-cap form factor layer.
- `Entry`: a cell's normalized inverse matrix, norm and Fresnel part,
  and the fitted parameters that start the next entry of its column.
- `Lobe`: an LTC, the clamped cosine pushed through a 3 x 3 matrix.

## Invariants and decisions

1. The output is bit-identical on every platform. `ltc::math` uses only
   `+ - * /` and `sqrt`, which are correctly rounded and never fused, in
   place of the platform's transcendental functions.
2. Threads never change a bit. The t = 0 row fits first, rough to
   smooth, each entry from its rougher neighbour; then each roughness
   column fits t = 1.. on one thread from that entry, and no thread
   reads another's column.
3. The table is checked in as `@generated` Rust blocks of 8192 `u16`,
   so builds never run the fitter.

## Dependencies

- `acacia-dev-support` (workspace root, task exit, `cargo run`
  environment); `half` for f16 bits; `sha2` for the digest.
- No dependents: `acacia-light3d` reads only the files it writes.

## Testing

- `src/tests/ltc/mod.rs` includes the checked-in `ltc.rs`, pins its
  SHA-256, checks each layer against brute-force integration in std f64
  math, re-fits the first entries against the checked-in bits and
  checks `ltc::math` against std.
- Step: `fast.dev-tests-ltc-table` (the crate is in
  `NAMED_STEP_PACKAGES`, so it has no breadth step).

## Entry points

- The `acacia-ltc-table` binary, run through `just generate ltc-table`
  (`.config/just/generate.just`). It takes no arguments.
