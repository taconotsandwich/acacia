# acacia-native-libs

Shared native dynamic-library discovery and staging for ELF and Mach-O
tool binaries.

Package: none. Zone: dev.

## Responsibilities

- Resolves pinned native library prefixes from `LD_LIBRARY_PATH`-style
  search paths whose prefix carries `share/licenses`.
- Collects transitive non-OS shared libraries required by ELF and thin
  Mach-O binaries against caller-supplied search directories.
- Stages collected libraries into a target native-library directory
  without following destination symlinks.
- Stays a dev-zone leaf utility: depends on no workspace crate, leaving
  bundle install-tree path rules in `acacia-paths` and bundle
  rewriting, signing and license checks in callers.

## Layout

| Module | Responsibility |
|---|---|
| crate root (`src/lib.rs`) | `NativeLibrary`, `NativeLibraryError`, `pinned_library_dirs`, `needed_libraries`, `stage_libraries` |

## Key types

- `NativeLibrary`: canonical source file path and staged library file
  name.
- `NativeLibraryError`: typed I/O, size-bound, binary parse, universal
  binary, naming, prefix conflict and destination staging errors.

## Invariants and decisions

1. Only absolute `LD_LIBRARY_PATH` entries whose parent directory holds
   `share/licenses` qualify as pinned prefixes, so system library
   directories stay excluded.
2. Libraries found in `search_dirs` are third-party input: reads of them
   are capped at `MAX_BINARY_BYTES`. The `tools` are the caller's own
   build outputs and are read at any size. Non-ELF, non-Mach-O or
   too-short files yield zero dependencies.
3. Mach-O fat universal binaries are refused with `UniversalBinary`, and
   libraries absent from `search_dirs` are treated as operating-system
   libraries.
4. `stage_libraries` leaves `lib_dir` uncreated when `libs` is empty,
   refuses symbolic links and mismatched preexisting files, and skips
   files already staged with identical bytes.

## Dependencies

- `goblin` for ELF (`Elf::parse`) and Mach-O (`Mach::parse`) load and
  dynamic dependency inspection; `tempfile` in tests.
- Listed in `UTILITIES` of `acacia-dev-policy`'s
  `ci_tools_do_not_link_engine_crates`.
- Dependents: `acacia-dev-bundle`, `acacia-dev-fixtures`.

## Testing

- Unit tests in `src/tests/lib.rs` cover error formatting and sources,
  pinned prefix filtering, non-ELF skipping, library byte-limit
  boundaries, uncapped tools, truncated ELF rejection, transitive ELF library
  collection, Mach-O dependency and universal binary handling, and
  invalid-name, invalid-destination, and idempotent/symlink-safe
  staging.
- Step: `breadth.acacia-native-libs`.

## Entry points

None.
