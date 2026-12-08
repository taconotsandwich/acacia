# acacia-fs

File-system helpers the engine and its tools share: recursive directory
walks, directory copies, `PATH` lookups and, with `watch`, a file watcher
that reports a path only once it has gone quiet.

Package: none. Zone: runtime.

## Responsibilities

- Owns one walk contract (`walk_files`, `walk_files_pruned`), so every
  caller sees the same ordering, symbolic-link and missing-root behavior.
- Owns executable lookup (`find_executable`, `find_executable_in`) and
  directory copies (`copy_dir_recursive`, `copy_dir_if_exists`).
- Owns the debounced watcher behind `acacia run --watch`, `acacia check
  --watch`, the asset watcher of `acacia-import` and the native-plugin
  hot reload of `acacia-dylib`.
- Knows nothing about projects, assets or packages.

## Layout

| Module | Responsibility |
|---|---|
| crate root (`src/lib.rs`) | `WalkOptions`, `SymlinkPolicy`, `MissingDir`, the walks over the `ignore` crate's parallel walker, the copies, the `PATH` lookups over `which` |
| `test_support` | `write_executable` on Unix (`test-support` or `#[cfg(test)]`): writes a script through `tee` and sets `0o755`, avoiding `ETXTBSY` races across concurrent test forks |
| `watch` | `EventWatcher` and `WatchBatch`; re-exports `notify` and `DebouncedEvent` |
| `watch::observed` | Builds the native watcher so every raw event also reaches the quiet tracker |
| `watch::identity` | `ObservedCache`, the debouncer's file-id cache, which also reports the ids it resolves renames with |
| `watch::pending` | `PendingEvents`: holds debounced events until every path they touch is quiet |

## Key types

- `WalkOptions`: sorted, missing root is an error, hidden entries kept,
  links returned as files and two worker threads by default; builder
  methods change each.
- `EventWatcher`: one native watcher under a `notify-debouncer-full`
  debouncer. `drain` returns the batches that are ready; it never blocks.

## Flow

The native watcher sends every create, modify, remove and write-close as
activity, and removes, folder creates and renames as structural changes,
to one channel; the debouncer sends its coalesced batches and the
identity cache the file ids it consults to the same channel. `drain`
folds them into `PendingEvents` and releases an event once nothing under
its paths, or under a structural change above them, has been seen for the
quiet period. Paths joined by a rename or a shared file id count as one.

## Invariants and decisions

1. A sorted walk sorts by path components, not by lossy strings, whose
   orders differ for sibling names that differ by `-` against a path
   separator.
2. Directory links below the root are never descended. `skip_dirs`,
   hidden entries and the `walk_files_pruned` predicate filter before a
   directory is scheduled, so a pruned subtree is never opened.
3. Only the root's own `NotFound` becomes an empty result with
   `MissingDir::Empty`; a root under a regular file stays an error.
4. An unset `PATH` resolves nothing, and a name holding a path separator
   is rejected rather than joined onto each directory.
5. Quiet is measured per path. An event is held while an earlier held
   event overlaps its paths, so events on the same paths leave in order.
   The upstream debouncer alone decides identities and event payloads.
6. `EventWatcher::new` rejects a zero quiet period before any thread
   starts, and builds the native watcher before the debouncer, whose
   thread cannot be stopped if construction fails. Dropping it stops the
   debouncer.

## Dependencies

- No workspace crate. External: `ignore`, `which`; `notify-debouncer-full`
  with `watch`.
- `ci_tools_do_not_link_engine_crates` in `acacia-dev-policy` (step
  `quality.dependency-contract`) lists it as a utility the CI tools may
  link; a utility depends only on other utilities.
- Dependents: `acacia-runtime`, `acacia-import`, `acacia-dylib`,
  `acacia-project`, `acacia-build`, `acacia-run`, `acacia-cli`,
  `acacia-editor`, `acacia-scripting-build`, `acacia-dev-bundle`,
  `acacia-dev-support`, `acacia-bench`, and (via `test-support` in
  dev-dependencies) `acacia-dev-check`, `acacia-test-runner`,
  `acacia-play-child`.

## Features

- `test-support`: exposes `test_support` (`write_executable` on Unix)
  for workspace test and example targets.
- `watch`: `EventWatcher`. Turned on by `acacia-cli`, `acacia-import`, and
  `acacia-dylib`'s `hot-reload`.

## Testing

- `src/tests/lib/` holds the walk, copy and lookup tests
  (`src/tests/lib/walk_contract.rs`, `src/tests/lib/executable.rs`, which
  also tests and reuses `test_support::write_executable` on Unix).
  `src/tests/watch/` drives `PendingEvents` through a synthetic channel
  and one native watcher; these compile only with `watch`.
- Step: `breadth.acacia-fs`.

## Entry points

None.
