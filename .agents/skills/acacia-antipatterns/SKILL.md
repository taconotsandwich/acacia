---
name: acacia-antipatterns
description: Acacia antipatterns that clippy can't catch, because they depend on what the engine means - which functions C# calls, which values come from a script, a file or a network peer, which systems run every frame, and which copies of a rule must agree. A checklist per area with what to look for and the fix. Use before writing or reviewing engine Rust in crates/, above all C ABI exports and -ffi crates, code that reads CLI, path, script or network input, schedules and fixed-step or per-frame systems, editor session and undo code, threads and locks, and Cargo manifests or features.
---

# Antipatterns clippy can't catch

Clippy and the verifier catch the mechanical rules on every build. The checks
here need judgment: each one is legal Rust that breaks something the engine
relies on. Code in the repo still breaks some of them, so don't take existing
code as the pattern to copy.

Each check says what to look for, then the fix. The N numbers name the kinds
of problem a check covers, so that a finding can cite one.

When you review, list each finding as `N<n> <file>:<line>: <what>: <fix>`.
Fix only what your brief covers and put the rest in your report. A fix that
needs a new shared API, such as one export guard or typed labels, is a
decision to report under `AGENTS.md`.

## The C# boundary (C ABI exports and -ffi crates)

1. **Panics at an export (N1, N26).** Look for an export with no
   `catch_unwind`, and for `AssertUnwindSafe` around code that writes the
   world and then carries on. Fix: no panic unwinds into C#, and a caught
   panic either poisons the world or rolls back and returns an error code.
   Editor dispatch that catches a panic rolls back or reloads the session.
2. **Counts from a script (N2).** Look for a count or length from C# used to
   size a buffer or index one. Fix: validate and cap it at the boundary.
3. **Raw slice and string reads (N3, N11).** Look for `slice::from_raw_parts`
   on an argument, or bytes trusted to end in NUL. Fix: read through
   `acacia_ffi_abi::read` (`slice`, `slice_mut`, `out_slice`, `utf8`,
   `c_str`), which check null, alignment and length; take `&CStr` for C
   strings.
4. **`bool` from C# (N4).** Look for a Rust `bool` parameter or field that C#
   fills with a byte. Any value but 0 or 1 is undefined behaviour. Fix: take
   `u8` and compare with 0. Check the descriptor in
   `crates/acacia-bindgen/api/` beside the Rust signature.
5. **Self pointers taken too early (N5).** Look for a raw pointer to a value
   taken before the value is moved into its `Box` or final place. Fix: take
   the pointer after the move, or pin the value.
6. **Memory both sides write (N6).** Look for `unsafe impl Sync` justified by
   a comment on memory C# can also write. Fix: a single-writer borrow flag,
   or copy at the boundary.
7. **Raw pointers from safe functions (N7).** Look for a safe `fn` that
   returns a pointer into component storage, valid only until the next
   structural change. Fix: return a guard with a lifetime, or make it
   `unsafe fn` with a `# Safety` section.
8. **Handles (N8, N10).** Look for a static `Mutex` map registry, or a raw
   `Box` or `Arc` pointer handed to C# as a handle. Fix: the generational
   `acacia_ffi_abi::HandleTable`, or `acacia_ffi_abi::SyncHandleTable` when
   threads share the table, so a stale or double release returns an error.
   Plugin function pointers live no longer than their library handle.
9. **Signature drift (N9).** The ABI contract test compares names only. When
   you add or change an export, compare every parameter and the return type
   with the C# side yourself.

## Untrusted input

Untrusted means CLI arguments, paths and names from users or project files,
script values, network peers, and clients of the inspection and HTTP servers.

10. **Paths (N12, N13).** Look for a name or relative path joined onto a root
    and then written or deleted, and for checks that reject `../` but not
    `..\`. Fix: validate the name (`acacia_pkg::manifest::validate_package_name`
    for packages), check the joined path stays under its root, and use the
    normalisers in `acacia-editor/src/project/paths.rs` instead of a new check.
11. **Peer input (N14, N15).** Look for received inputs passed on unchecked,
    and one queue shared by all peers. Fix: drop inputs at or below the last
    applied sequence for that peer, cap inputs per tick, and give each peer
    its own quota.
12. **Servers (N16).** Look for a thread per connection or no idle timeout.
    Fix: a bounded pool and an idle timeout.

## Engine invariants

13. **Time (N17, N18, N19).** Look for a local fixed-step constant, a fixed
    pass that reads the frame delta, or a clock that ignores time scale. Fix:
    read the step from acacia-ecs's `FixedTimestep` resource, apply the time
    scale, and carry the remainder of a rejected step.
14. **Order you publish (N20).** Look for `HashMap` or `HashSet` iteration
    feeding events, replays, networking or snapshots. Fix: sort first, or use
    an ordered map.
15. **Schedule labels and order (N21, N22).** A string label that matches no
    system is ignored silently, so a typo drops the constraint. Fix: copy the
    label from where it is defined, prefer a typed label, and declare every
    ordering you rely on instead of leaning on plugin registration order.
16. **Lifecycle state (N23).** Look for a public setter on load or lifecycle
    state, a state flag set before its data, or a refcount that saturates.
    Fix: crate-private setters, data before state, and an assert on underflow.
17. **Invariants in public fields (N24).** Look for a newtype with an
    invariant and a `pub` field, such as an id with separate even and odd
    ranges. Fix: a private field and checked constructors.
18. **Undo across disk (N25).** Look for an editor step that changes several
    files and records history as if all of them succeeded. Fix: make it one
    transaction, or record what actually reached disk.
19. **Change detection (N27).** A mutable query term, component lookup or
    resource marks its value changed on the first write, even when the write
    changes nothing. Look for a system that assigns the same value every
    frame. Fix: `write_if_changed`, or compare first and write only what
    differs.
20. **Paired bookkeeping (N28, N29).** Look for a map with a reverse map, or
    an arena behind a queue. Fix: remove both directions together, and
    reclaim arena bytes when events coalesce.

## Blocking and threading

21. **Blocking a script can reach (N30).** Look for a blocking GPU readback,
    or a thread spawned per call, on a path C# can call. Fix: read back
    asynchronously on a later frame, on a shared worker.
22. **Waits with no timeout (N31).** Look for the editor UI calling `recv` on
    the session thread. Fix: `recv_timeout` and a busy state.
23. **Under a lock (N33, N34).** Look for a waker called, or a linear scan
    run, while a mutex is held. Fix: wake after unlocking, and index by id.
24. **Per-thread state (N32).** Look for state such as profiler timings kept
    in a thread local that the reader never sees. Fix: a shared collector.

## Frame-time and memory cost

Assume a system or render pass runs every frame unless it says otherwise.

25. **GPU objects per frame (N35).** Look for buffers or bind groups created
    inside a render pass. Fix: create once, rebuild on change.
26. **Unbounded caches (N36).** Look for a cache, atlas or history with no
    eviction, above all one keyed by changing values such as a score's text.
    Fix: an LRU or a sweep of unused keys, partial uploads, a history cap.
27. **Rebuilds and rescans (N37, N39).** Look for a graph rebuilt from Strings
    and closures each frame, a cache matched on a hash alone, or a scan of the
    whole world or scene when little changed. Fix: cache by structure and
    compare fully, keep indexes, rebuild on change.
28. **Allocation in hot paths (N40).** Look for a `Box`, `String` or `Vec`
    per event, command or frame. Fix: reuse buffers, arenas or interned ids.
29. **Resources taken out and put back (N41).** An early return or panic
    between the remove and the insert loses the resource, and its change
    ticks reset. Fix: borrow it in a scope.
30. **Render graph names (N38).** A string resource name that is misspelt
    panics at runtime. Fix: use the name's constant or a typed handle.

## API and architecture

31. **A second copy (N42, N47).** Before writing a cull pass, undo model,
    value enum, codec, route or child-process handling, find the one that
    exists and extend it. Child processes go through
    acacia-process-supervisor.
32. **Errors that lose the cause (N43).** Look for `String` or
    `&'static str` errors, and code that matches on message text. Fix: an
    error enum, and one error-code table at the FFI.
33. **Routes (N44).** Look for routes matched by string outside the table.
    Fix: register them through `RouteSpec` in acacia-editor-protocol.
34. **God types (N45).** Don't grow `EditorSession`, `EditorServices` or
    acacia-material when a new type would fit. Look for new `RefCell` fields
    on them.
35. **Core code that names packages (N46).** The placement rules in the
    acacia-change skill apply: a package registers itself.
36. **Numbers kept as strings (N48).** Store the number; format it on
    display.
37. **Facade re-exports (N49).** `AGENTS.md` bans glob re-exports, and that
    includes `pub use` of a whole dependency such as glam.

## Build and crate structure

38. **Dev-dependency cycles (N50).** Look for a dev-dependency on a crate
    that depends on yours. Fix: move the shared test helper into a leaf
    crate.
39. **Features (N51, N52).** Look for a long `cfg` expression copied again,
    and feature lists copied by hand between editor packages. Fix: one named
    feature or alias, and build the feature combinations you add.

## Script types and plugin images

40. **Process-global state in script-type methods.** Methods on script
    types, and every `check_*` and `apply_*` helper, must touch only `self`
    and their arguments. Never read or store process-global statics, ids,
    revisions, or queues in them: a Rust plugin dylib links its own copy of
    every static, so state diverges silently between the host and plugin
    images. Pass ids, revisions, and queues from the host through
    `ScriptCtx` seams, or assign them in engine systems running in the host.
