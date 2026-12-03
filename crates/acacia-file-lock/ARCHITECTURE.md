# acacia-file-lock

The one advisory file lock of the workspace: `FileLock`, a guard over the
`std` file locks that unlocks explicitly when it drops.

Package: none. Zone: runtime.

## Responsibilities

- Owns `FileLock` and `TryLockError`: exclusive and shared locks, blocking
  and non-blocking.
- Is the only caller of `std::fs::File::lock`, `try_lock`, `lock_shared`
  and `try_lock_shared`. The workspace clippy configuration lists them as
  `disallowed_methods` everywhere else and points at `FileLock`; this
  crate alone takes the exception.
- Holds no paths, no retries and no deadlines. Waiting for a lock under a
  budget is `lock_file` and `lock_file_shared` in
  `acacia-process-supervisor`.

## Layout

| Module | Responsibility |
|---|---|
| crate root (`src/lib.rs`) | `FileLock`, `TryLockError` and the `Drop` that unlocks |

## Key types

- `FileLock`: owns the held `File`; `file` lends it out for reads and
  writes.
- `TryLockError`: `WouldBlock` hands the `File` back, so a caller polls
  without reopening it; `Error` carries the I/O error.

## Invariants and decisions

1. Dropping the guard unlocks the file explicitly instead of only closing
   it. On Unix `std` locks with `flock`, which belongs to the open file
   description: a child forked by another thread inherits the descriptor
   until it execs, and closing this process's `File` alone would leave the
   lock held for as long as that child lives.
2. A failed non-blocking attempt never drops the file, so a retry loop
   keeps one open description.

## Dependencies

- No workspace crate; `tempfile` for tests only.
- `ci_tools_do_not_link_engine_crates` in `acacia-dev-policy` (step
  `quality.dependency-contract`) lists it as a utility the CI tools may
  link; a utility depends only on other utilities.
- Dependents: `acacia-process-supervisor`, `acacia-paths`, `acacia-asset`,
  `acacia-project`, `acacia-pkg`, `acacia-build`, `acacia-editor-cli`,
  `acacia-editor-host`, `acacia-editor-protocol` (the editor startup
  lock), `acacia-scripting-build`, `acacia-test-runner`,
  `acacia-dev-check`, `acacia-dev-fixtures`, `acacia-dev-bundle` and
  `acacia-bench`; `acacia-cli`, `acacia-editor`, `acacia-audio` and
  `acacia-boot-linkcheck` in their tests.

## Testing

- `src/tests/lib.rs`:
  `dropping_the_guard_releases_a_lock_that_an_inherited_descriptor_shares`
  holds invariant 1 with a cloned descriptor;
  `a_held_lock_hands_the_file_back_for_a_retry` holds invariant 2.
- Step: `breadth.acacia-file-lock`.

## Entry points

None.
