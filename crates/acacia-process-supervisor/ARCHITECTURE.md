# acacia-process-supervisor

Contained child processes for every tool that starts one: spawn a
command with its whole process tree under control, run it with bounded
output, deadline and cancellation, speak a line protocol with it, and
share one multi-process trace.

Package: none. Zone: tooling.

## Responsibilities

- Owns process-tree containment on Unix and Windows, the bounded run of
  one command, the line-framed channel used by worker processes, file
  lock waits under the same deadline, and trace file propagation.
- Lets a program whose standard output is its answer keep it from
  everything else that prints in the process or in its children.
- Reports whether cleanup finished on every failure, so callers never
  assume a tree is gone when it is not.
- Holds no engine knowledge: it is a utility leaf whose only workspace
  dependency is `acacia-file-lock`.

## Layout

| Module | Responsibility |
|---|---|
| `lib.rs` | `ProcessContainment` (`spawn`, `spawn_bound_to_parent`, `request_stop`, `terminate`, `is_empty`, `host_guarantee`), `write_executable`, `ProcessSpawnError` and `ProcessSpawnStage`, `ProcessContainmentGuarantee`, `process_is_running`, `child_has_exited`, `wait_error_means_reaped`, bounded abort and reap |
| `unix`, `windows` | The platform halves: a separate process group with group signals through `rustix`, the `sh` that kills a group once this process is gone, and the writer of an executable file; a suspended start, a job object with kill on close, then resume through `windows-sys` |
| `command` | `run_captured`, `check_cancellation`, `lock_file`, `lock_file_shared`, `ProcessRunError` and `ProcessRunErrorKind` |
| `capture` | `BoundedPipeCapture`, `BoundedPipeOutput`, `PipeCaptureError`: reader threads capped at `MAX_CAPTURE_BYTES_PER_STREAM`, `display_output` previews |
| `line_channel` | `LineChannel`, `LineChannelError`, `LineChannelCleanup`, `LineChannelCleanupError`: request and answer frames over a child's standard streams, a TCP socket or any reader and writer, capped at `MAX_LINE_FRAME_BYTES`; `tcp` and `transport` hold the socket and worker thread halves, `stderr` the reader of a child's standard error (`StderrLines`, `MAX_STDERR_LINES`, `MAX_STDERR_LINE_BYTES`) |
| `standard_streams` (Unix) | `take_stdin` and `take_stdout`: the stream as a file of the caller's own, while file descriptor 0 reads nothing and 1 goes to standard error |
| `trace_env` | `TRACE_OUT_ENV`, `TRACE_EPOCH_NS_ENV`, `propagate_trace_env` |
| `trace` (`trace`) | `init_process_logging`, `TraceConfig`, `TraceGuard`, `TraceWriterLayer`, `finalize_trace` |

## Key types

- `ProcessContainment`: the handle on a spawned tree; its
  `host_guarantee` is `CompleteDescendantTree` on Windows and
  `ProcessGroupOnly` on Unix, where a descendant that starts its own
  session escapes. `request_stop` asks the tree to end by itself: `SIGTERM`
  to the group on Unix, nothing on Windows, where a contained process gets
  the Ctrl-C of the console it shares. `terminate` ends it. A tree from
  `spawn_bound_to_parent` also ends when this process is killed.
- `ProcessRunError`: kind (canceled, deadline, spawn, capture, wait,
  descendants), captured output and `cleanup_complete`; it serializes
  with serde.
- `LineChannel`: one request at a time with `exchange`, fire and forget
  with `send_oneway`; any failure retires the channel and every later
  call returns the remembered reason, which `takes_requests` tells without
  a call. `spawn` leaves a child the caller's
  standard error; `spawn_reading_stderr` passes it on there line by line
  and keeps the lines for `take_stderr_lines`. Its reader ends with the
  child, also when a descendant holds the pipe open, and the last lines
  are there once the channel is retired.

## Flow

`run_captured` checks cancellation and deadline before spawning,
starts the command through `ProcessContainment::spawn`, attaches pipe
capture and polls until the root exits. It then waits a short grace for
descendants; if any remain it inspects the contained processes and their
command lines, terminates the containment and fails with `Descendants`,
unless every one of them is a helper the caller named by the file name of
its executable: those are ended and the run succeeds.
Cancellation, deadline, capture overflow or a wait error abort the whole
tree, reap the root and finish the readers.

## Invariants and decisions

1. User code never runs outside containment: Unix starts the child in
   its own process group; Windows starts it suspended and resumes it
   only after it joins the job. If attaching fails, the prepared child
   is killed and reaped, and the error says whether that finished.
2. Exit probes never reap: `child_has_exited` leaves the child for one
   later `wait`, so its status is never lost.
3. A containment counts as empty only after the root is reaped. Once the
   group leader is reaped, non-leader members already in zombie state
   awaiting `init` reaping do not keep the group non-empty, provided on
   Linux that `/proc/<pid>/stat` reports `num_threads <= 1` (`state=Z`
   with `num_threads > 1` means only the main thread exited while other
   threads still execute). Abort terminates repeatedly until the group is
   empty, since a child forked during the kill can miss the signal on
   macOS.
4. Cleanup is bounded even with no deadline; a command without a
   deadline may run for as long as it takes.
5. Output and frames are capped; an overflowing stream fails the run or
   retires the channel instead of growing without bound. Standard error
   lines nobody takes push the oldest out, and `StderrLines` counts those.
6. `process_is_running` counts a permission error as running, so a
   caller never discards a session it cannot inspect.
7. On Unix `write_executable` has a `tee` process write the file and waits
   for its end; this process never opens the file for writing. A child that
   has yet to exec holds copies of this process's descriptors only, so
   running the file cannot fail with `ETXTBSY`, however other children of
   this process are started. The file is written beside its path and renamed
   there once it is complete, so a failed write leaves the path as it was.
8. Child processes inherit the active trace path and epoch unless the
   command sets them, so every process writes into one trace; the root
   owner merges the JSONL sidecar into Chrome trace JSON under a file
   lock.

## Dependencies

- `acacia-file-lock` for lock waits and the trace sidecar lock;
  `thiserror`; `rustix` on Unix, `windows-sys` on Windows; `tracing`,
  `tracing-subscriber` and `serde_json` with `trace`.
- Must not depend on other workspace crates: the `dependency_contract`
  test `ci_tools_do_not_link_engine_crates` in `acacia-dev-policy`
  allows only `acacia-file-lock`.
- Dependents: `acacia-import`, `acacia-import-protocol`,
  `acacia-editor`, `acacia-build`, `acacia-cli`, `acacia-run`,
  `acacia-test-runner`, `acacia-launcher`, `acacia-dev-support` and
  other tools that start processes.

## Features

- `trace`: the `trace` module, installing stderr `fmt` logging with a
  per-layer `EnvFilter` (`RUST_LOG` or caller default), optional
  unfiltered `TraceWriterLayer` Chrome duration events, and an optional
  caller layer. `acacia-cli`, `acacia-play-child` and `acacia-import`
  (`import-worker`) turn it on.

## Testing

- `src/tests/` covers bounded runs, cancellation and deadlines, escaped
  descendants, capture floods, lock waits, the line channel over
  sockets and streams, liveness, filter resolution, and the Unix and
  Windows containment halves (`unix.rs`, `windows.rs`) with helper child
  processes.
- `tests/integration/` checks containment against real process trees,
  among them one whose parent is killed,
  who still reads standard input and what still reaches standard output
  once they are taken (`standard_streams.rs`), the standard error lines of
  a child that ends (`stderr_lines.rs`) and, in `trace.rs`, stderr
  logging, `RUST_LOG` overrides, unfiltered extra layers, and a trace
  merged from a root and supervised children.
- `src/tests/capture.rs` injects queued output and read failures;
  `src/tests/trace_lifecycle.rs` checks root-guard finalization and
  trace duration units with a supplied span start.
- Steps: `breadth.acacia-process-supervisor` (with `trace`),
  `fast.test-framework-process`.

## Entry points

None.
