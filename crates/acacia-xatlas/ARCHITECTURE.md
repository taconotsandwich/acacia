# acacia-xatlas

A safe wrapper over the vendored xatlas C++ library that generates
lightmap UVs for one indexed triangle mesh, with byte-identical output on
every host.

Package: none. Zone: tooling.

## Responsibilities

- Owns `generate`, the only entry point: validate a mesh and options,
  run xatlas through a small C bridge, copy the result out and validate
  it again.
- Owns the portability of that result. The C++ build and the math the
  library calls are pinned so an imported asset's bytes do not depend
  on the host C library or compiler.
- Knows nothing of models, assets or settings; `acacia-model-import`
  decides when to generate and remaps the mesh attributes.

## Layout

| Module | Responsibility |
|---|---|
| `src/lib.rs` | `generate`, `Atlas`, `GenerateError`, the `extern "C"` bridge declarations and the owning handle that destroys the native atlas |
| `math` | `#[unsafe(no_mangle)]` float functions over `libm` that the C++ code calls instead of the platform C library |
| `native/bridge.cpp` | `acacia_xatlas_generate`, `acacia_xatlas_copy`, `acacia_xatlas_destroy` |
| `native/upstream.cpp` | Includes the upstream `xatlas.cpp` with the math and `qsort` names redirected |
| `build.rs` | Checks the vendored source of a checkout through `.config/vendor/sources.cmake`, then compiles both C++ files with `cc` |

## Key types

- `Atlas`: per output vertex its UV in `0..=1` and the index of the
  input vertex it copies (`vertex_sources`), the remapped `indices` and
  the atlas size in texels.
- `GenerateError`: `InvalidMesh` and `InvalidOptions` before the native
  call, `Parameterization` when xatlas fails, `InvalidOutput` when its
  result breaks a check.

## Invariants and decisions

1. Output is deterministic and portable. `build.rs` turns off fast math,
   FP contraction, builtins and xatlas threading; `native/upstream.cpp`
   routes `sqrtf`, `acosf`, `atan2f` and the rest to the `libm` exports
   in `math`, and replaces `qsort` with a fixed insertion sort, because
   the platform versions round or order differently.
2. Input is normalized into the unit cube before packing, so the result
   does not depend on the mesh's scale or position. Degenerate or
   collinear triangles, non-finite positions, out-of-range indices, a
   resolution outside `16..=4096` and padding of half the resolution or
   more are refused before any native call.
3. The bridge packs into exactly one atlas, halving the texel density in
   a bounded loop until all charts fit, and reports an error otherwise.
4. Every native result is checked before it is returned: UVs finite and
   in range, every index and vertex source in bounds, every output
   corner pointing at its original vertex, and no zero-area triangle.

## Dependencies

- No workspace crate except `acacia-ffi-abi` on Windows MSVC, whose
  `native_export` exports the `math` functions from the host image.
  Builds with `cc`. In a checkout it needs CMake for the source check; the
  source a bundle ships (`engine-build.json` at its root) was checked by the
  bundle's own build.
- Dependent: `acacia-model-import`, from
  `crates/acacia-model-import/src/lightmap_uv.rs` under its `mesh`
  feature.

## Testing

- `src/tests/lib/` pins FNV digests of the atlas bytes for a tetrahedron
  and a curved grid, checks concurrent calls agree byte for byte, and
  covers rejected input and the vertex-source mapping.
- Steps: `breadth.acacia-xatlas`.

## Entry points

- `generate`.
