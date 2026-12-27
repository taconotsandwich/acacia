# acacia-wgsl-minify

A build-script library that writes comment-free, unindented copies of a
crate's WGSL sources into `OUT_DIR`, so the shaders a renderer crate
embeds with `include_str!` ship smaller.

Package: none. Zone: tooling.

## Responsibilities

- `minify`: strips `//` and nested `/* */` comments, leading indentation
  and trailing whitespace, line by line.
- `mirror_minified_shaders`: walks a source directory, writes every
  `.wgsl` file minified under `OUT_DIR`, and prints `rerun-if-changed`
  for the directory and each file. It panics on any I/O error, which
  fails the build.
- Never modifies the source `.wgsl` files.

## Layout

| Module | Responsibility |
|---|---|
| `minify` | The line-preserving transform |
| `build_support` | `mirror_minified_shaders` and the directory walk |

## Key types

None.

## Invariants and decisions

1. The output has exactly as many lines as the input. Comment-only and
   blank lines become empty lines, and a multi-line block comment keeps
   its newlines. `acacia-shader` maps preprocessor errors through a
   `SourceMap` of per-file line numbers, which minification must not
   shift.
2. Whitespace between tokens is never collapsed, and a block comment
   between two tokens leaves one space, so tokens are never joined.
3. WGSL has no string literals, so the comment scan keeps no string
   state.

## Dependencies

- No dependencies.
- A build dependency of the crates that embed WGSL: `acacia-render`,
  `acacia-render2d`, `acacia-render3d`, `acacia-material`, `acacia-post`,
  `acacia-light2d`, `acacia-light3d`, `acacia-environment`,
  `acacia-terrain`, `acacia-terrain2d`, `acacia-tilemap`, `acacia-water`, `acacia-vfx`,
  `acacia-ui-paint`. Each calls it from its `build.rs`.

## Testing

- `src/tests/minify/mod.rs`: line-count preservation, comment forms,
  nesting, CRLF input, an unterminated block comment and idempotence.
- Step: `breadth.acacia-wgsl-minify`.

## Entry points

- `mirror_minified_shaders`, the single call in a renderer crate's
  `build.rs`.
