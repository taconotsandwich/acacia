# acacia-fs

File-system helpers the engine and its tools share: recursive directory
walks, directory copies, `PATH` lookups and, with `watch`, a file watcher
that reports a path only once it has gone quiet.

Package: none. Zone: runtime.

## Responsibilities

- Owns one walk contract (`walk_files`, `walk_files_pruned`,
  `walk_files_ignoring`), so every caller sees the same ordering,
  symbolic-link, ignore-file and missing-root behavior.
- Owns gitignore-style custom ignore-file matching (`IgnoreRules`,
  `IgnoreError`), loading a named ignore file at a root and its
  non-ignored subdirectories with standard gitignore precedence.
- Owns executable lookup (`find_executable`, `find_executable_in`) and
  directory copies (`copy_dir_recursive`, `copy_dir_if_exists`).
- Owns the rule that tells from a file's metadata whether it changed since
  it was read (`FileStamp`, `read_if_changed`, `is_settled`).
- Owns the debounced watcher behind `acacia run --watch`, `acacia check
  --watch`, the asset watcher of `acacia-import` and the native-plugin
  hot reload of `acacia-dylib`.
- Knows nothing about projects, assets or packages.

## Layout

| Module | Responsibility |
|---|---|
| crate root (`src/lib.rs`) | `WalkOptions`, `SymlinkPolicy`, `MissingDir`, the walks over the `ignore` crate's parallel walker, the copies, the `PATH` lookups over `which` |
| `ignore_rules` | `IgnoreRules` and `IgnoreError`: gitignore-rule matching for custom ignore files across a root and its subdirectories |
| `file_stamp` | `FileStamp`, `read_if_changed` and `is_settled`: a file modified less than two seconds before it was read, or in the future, never vouches for what was read |
| `watch` | `EventWatcher` and `WatchBatch`; re-exports `notify` and `DebouncedEvent` |
| `watch::observed` | Builds the native watcher so every raw event also reaches the quiet tracker |
| `watch::identity` | `ObservedCache`, the debouncer's file-id cache, which also reports the ids it resolves renames with |
| `watch::pending` | `PendingEvents`: holds debounced events until every path they touch is quiet, and keeps the waker |
| `watch::settle` | `Settler`, the thread that times the quiet period, and the `Signal` that wakes it |

## Key types

- `WalkOptions`: sorted, missing root is an error, hidden entries kept,
  links returned as files and two worker threads by default; builder
  methods change each.
- `IgnoreRules`: compiled gitignore matchers keyed by root-relative
  directory, supporting both point queries (`is_ignored`,
  `is_ignore_file`) and directory pruning during `walk_files_ignoring`.
- `EventWatcher`: one native watcher under a `notify-debouncer-full`
  debouncer. `drain` returns the batches that are ready; it never blocks.
  `set_waker` takes a `std::task::Waker` that is woken when `drain` has a
  batch to hand over, so its owner sleeps instead of draining on a timer.

## Flow

The native watcher sends every create, modify, remove and write-close as
activity, and removes, folder creates and renames as structural changes,
to one channel; the debouncer sends its coalesced batches and the
identity cache the file ids it consults to the same channel. `drain`
folds them into `PendingEvents` and releases an event once nothing under
its paths, or under a structural change above them, has been seen for the
quiet period. Paths joined by a rename or a shared file id count as one.
An access changes nothing, so the observer keeps it from the debouncer:
the owner is not woken for the files its own last pass read.

The debouncer raises the `Signal` with each batch it sends. The `Settler`
thread then folds the channel in, sets the settled events aside for the
next `drain`, and sleeps until the first event still held can settle. When
a drain has something to hand over, a failure or a settled event, it wakes
the waker.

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
   starts. It builds the native watcher first, with the channel its
   observer reports to, and hands it to the debouncer. The debouncer's
   thread sleeps while no event is pending. Dropping the watcher stops
   the debouncer, then stops and joins the settle thread.
7. The settle thread sleeps while no event is held. A batch, a waker being
   set and the time a held event can settle are all that wake it: raw
   activity only puts an event off, so the thread reads it when that time
   comes and sleeps again.
8. The waker is woken once for what waits, after the queue is unlocked.
   `drain` clears that, so a batch that settles after a drain wakes it
   again; `set_waker` clears it too, so a waker set while a batch waits
   hears of it. A watcher without a waker settles the same way and wakes
   no one.

## Dependencies

- No workspace crate at build time; its tests use `acacia-process-supervisor`
  as a dev-dependency. External: `ignore`, `which`; `notify-debouncer-full`
  with `watch`.
- `ci_tools_do_not_link_engine_crates` in `acacia-dev-policy` (step
  `quality.dependency-contract`) lists it as a utility the CI tools may
  link; a utility depends only on other utilities.
- Dependents: `acacia-runtime`, `acacia-import`, `acacia-dylib`,
  `acacia-project`, `acacia-build`, `acacia-run`, `acacia-cli`,
  `acacia-editor`, `acacia-scripting-build`, `acacia-dev-bundle`,
  `acacia-dev-support`, `acacia-bench`.

## Features

- `watch`: `EventWatcher`. Turned on by `acacia-cli`, `acacia-import`, and
  `acacia-dylib`'s `hot-reload`.

## Testing

- `src/tests/lib/` holds the walk, copy and lookup tests
  (`src/tests/lib/walk_contract.rs`, `src/tests/lib/executable.rs`, which
  writes its fixture tools through
  `acacia_process_supervisor::write_executable`, a dev-dependency), and
  `src/tests/ignore_rules/` holds the gitignore-rule and `walk_files_ignoring`
  tests, `src/tests/file_stamp.rs` those of the stamp.
  `src/tests/watch/` drives `PendingEvents` through a synthetic channel
  and one native watcher, and `src/tests/watch/settle/` the settle thread
  through a synthetic channel on the real clock; these compile only with
  `watch`.
- Step: `breadth.acacia-fs`, which runs with `watch` on.

## Entry points

None.
