---
name: acacia-prove
description: Runs Acacia's proof tools with just prove - Kani and Miri as their verifier steps, and cargo-mutants mutation testing in the diff, package, render and sweep scopes, with the host package gate, the files left out, baselines, timeouts, output folders and reading outcomes. Use when running Kani, Miri or mutants, or reading their results.
---

# Proof tools

```bash
just prove kani [--engine-profile <selector>]
just prove miri [--engine-profile <selector>]
just prove mutants [diff|package|render|sweep] [OPTIONS]
just prove mutants --help
```

`--profile` records the run's CPU, memory and disk use, as for
`just check`. The tool versions are pinned in `.config/dev-tools.toml`
(`kani-verifier`, `miri-toolchain`, `cargo-mutants`).

## Kani and Miri

Each runs its verifier step through `just check`, with the justfile's
`host-tiers` and every cross tier skipped, so the step's host gate,
timeout, engine profile and log apply (`.agents/skills/acacia-check/SKILL.md`).
Both accept `--engine-profile <selector>`, defaulting to run-steps'
minimum-scope derived profile; any other argument prints the usage and exits 2.

| Command | Step | Host tier | Timeout |
|---|---|---|---|
| `just prove kani` | `kani.classification` | `dev-only-host` | 14400 s |
| `just prove miri` | `soundness.miri` | `dev-only-host` | 3600 s |

`dev-only-host` is macOS on Apple silicon and Linux x86_64. On any other
host the step is left out, and run-steps ends the run with its error. The
step log is in the log dir run-steps names.

### Kani

- The harnesses are listed by package in
  `crates/acacia-dev-formal/src/kani/registry.rs`, each with the scope it
  proves. The step runs only the harnesses listed there.
- The step deletes `target/verification/kani/classification.json`, then
  runs one `cargo kani -p <package> --lib --exact` per package, with
  `--default-unwind 1`, the CaDiCaL solver, two harnesses at a time and
  1800 s per harness. A group marked so adds `--no-default-features`.
- Each package's export is `target/verification/kani/<package>.json`, and
  every listed harness must appear in it.
- The evidence is `target/verification/kani/classification.json`: the
  source identity of the whole tree, the contract and each package's
  export. The run ends with
  `Classification proof evidence: target/verification/kani/classification.json`.

### Miri

- The packages and the libtest filters it interprets are in
  `crates/acacia-dev-formal/src/miri.rs` (`PACKAGES`): `acacia-ffi-abi`,
  `acacia-script-rs`, `acacia-scripting-core` (feature `managed`) and
  `acacia-scripting-ffi`.
- It runs one `cargo +<miri-toolchain> miri test -p <package> --lib` per
  package, one test thread at a time, with
  `MIRIFLAGS=-Zmiri-disable-isolation -Zmiri-ignore-leaks`. A missing
  toolchain is reported, never installed.
- It passes with
  `miri: <n> tests passed across <n> packages; no undefined behavior reported`.
  It fails on any `error: Undefined Behavior`, on an unsupported operation
  (validation incomplete), and on a package whose run failed or ran no
  test.
- Outside its selection: linker-generated distributed slices and
  real-thread rendezvous.

## Mutants

```bash
just prove mutants                           # diff against main
just prove mutants diff [--base <rev>] [--engine-profile <selector>]
just prove mutants package <name> [--test-package <name>]... [--shard k/N] [--engine-profile <selector>]
just prove mutants render [--engine-profile <selector>]
just prove mutants sweep [--engine-profile <selector>]
```

| Scope | Mutates | Output |
|---|---|---|
| `diff` (default) | the Rust lines changed since the merge base with `--base` (default `main`), uncommitted edits included, in the packages that own them | `target/mutants/diff/<package>` |
| `package <name>` | one package; `--test-package` names the packages whose tests run in place of its own (name the package too to keep its tests), `--shard k/N` takes every Nth mutant from the kth (round-robin), so one shard samples the whole package | `target/mutants/<name>`, or `target/mutants/<name>-<k>-of-<N>` |
| `render` | `crates/acacia-render/src/config/merge.rs` and `config/registry.rs` | `target/mutants` |
| `sweep` | every workspace member; manual or overnight only | `target/mutants/sweep/<package>` |

`diff` and `sweep` run cargo-mutants once per package, each printing
`==> Mutating <package>` and its own outcomes; the run fails naming every
package that failed.

`--base` is only for `diff`; a package name, `--test-package` and
`--shard` are only for `package`.

`.config/mutants-samples.tsv` holds the sample a package is held on, one
row each: the package and a shard count N, sorted by package. Without
`--shard`, `package <name>` runs round-robin shard 0/N of its row and
prints `==> The sample of <name>: shard 0/N, from
.config/mutants-samples.tsv`; a package with no row runs whole. Every
run refuses a malformed row, and a `package` run a row for no workspace
package, before anything else.

`diff` runs only the tests of the packages that own the changed lines,
never their dependents', on purpose: a crate's own tests judge its code.
`AGENTS.md` makes `diff` part of every Rust change.

### What a run does

1. **Engine profile and package gate.** Before planning, the run resolves
   one engine profile and prints `==> Engine profile <label> (<source>, <n>
   packages); every just plan and just check gets --engine-profile
   <selector>` (leaving `<source>` out when it equals `<label>`). With
   `--engine-profile <selector>`, it uses that bundled profile, comma list
   of `acacia-*` package ids, or profile `.toml` path. Without it, the run
   derives the minimum scope from what it mutates, using the same derivation
   as `just check`:
   - `diff`: paths changed since the merge base with `--base` (default
     `main`), uncommitted and untracked files included (`full` on an empty
     change);
   - `package <name>`: every git-visible file owned by `<name>` (outside
     nested members), as if all of them had changed;
   - `render`: its two configuration files;
   - `sweep`: `full`.

   Before planning, the gate runs `just probe::gpu-adapter-any` once and
   prints `==> GPU tests: on (<adapter>)` when the probe exits 0 with a
   usable GPU adapter or `==> GPU tests: off (no usable GPU)` on exit 77
   (any other exit fails the run). It then runs one
   `just plan <host-tiers> --skip-tier <each cross tier> --engine-profile
   <selector> --json`, and every later `just plan` and `just check` of the
   run receives the same `--engine-profile <selector>`.
   A package's breadth steps are `breadth.<name>` and its variant and
   explicit rows, `breadth.<name>.<label>`; a package with variant rows has
   no plain step. A package with no breadth step, here or for another host
   (the named-step packages), is tested through its own steps instead: every
   `libtest` step whose plan `group` is exactly `<name>[<features>]`, or
   that followed by ` target-dir=...` or ` CARGO_INCREMENTAL=0`. On a host
   where `probe::gpu-adapter-any` finds a usable GPU, each package also
   includes every planned single-package `libtest` step of it in the `gpu`
   tier (with its environment, features and fixtures), and announces per
   package whether GPU tests ran for its tests:
   `==> GPU tests: on for <name> (<adapter>; steps: <step ids>)`,
   `==> GPU tests: none for <name> (gpu entries stay uncounted)` when it has
   `gpu` ledger entries but no `gpu`-tier step, or
   `==> GPU tests: none for <name>`. On a host without a GPU, selection
   omits those steps for breadth packages. Nextest,
   recipe, release, cross-target and other-variable steps are other builds.
   A step left out by the engine profile (`outside profile`, `full only`, or
   `after <producer>` for a profile-excluded producer) never runs in a
   baseline and contributes no features to mutation builds, so no mutant is
   judged by a step that did not run. A package is in when at least one of
   its steps is planned on this host under the profile, printing
   `==> No breadth verifier step, tested through its own steps: <name>
   (<step ids>)` for a named-step package and
   `==> Left out by the engine profile, not run as tests of <name>: <id>
   (<reason>), ...` when the profile leaves some of its steps out.
   Otherwise:
   - `==> Not run on this host, left out: <name> (needs hosts: ...)`,
   - `==> Outside the engine profile, left out: <name> (<reasons>)`, or
   - `==> No breadth or single-package test step, left out: <name>`.

   `diff` and `sweep` drop those packages (including any package excluded from
   the verifier). `package` and `render` stop instead, naming the hosts or
   engine profile, and so does a left-out test package.
2. **Ledger**, every scope. `.config/mutants-uncounted.tsv` holds the
   mutants the score leaves uncounted, one per line: package, the exact
   name `cargo mutants --list` prints, a category and why. The category
   is `equivalent` (both behave the same for every input a caller can
   give), `production` (a test can catch it only after a production
   change: a clock it cannot inject, an editor host, a guard no
   dependency reaches, a known bug), `gpu` (only GPU tests reach it:
   judged like any other mutant when the run selects at least one
   `gpu`-tier step for that package's tests, and otherwise uncounted, as
   on a host without a GPU), or `audio-device` (only tests that
   need an audio device reach it; uncounted everywhere).
   Before the baseline, the run refuses a malformed entry, an unknown
   category, an entry for no workspace package, and an entry of a
   package it mutates that names none of its mutants (the code moved:
   update the line and column). Ledgered mutants run like any other, so
   the ledger never shifts a shard. For every active category (all four
   when no `gpu`-tier step covers the package's tests; `equivalent`,
   `production` and `audio-device` when one does), a missed entry is left
   out of the score and prints
   `==> Uncounted, <category> (<reason>): <mutant>`, and one the tests
   catch or time out on fails the run, naming the entry as wrong or
   stale. When a `gpu`-tier step runs for the package, its `gpu` entries
   are judged normally: caught or timed out passes (not stale), and missed
   counts as missed.
3. **Snapshot.** The tracked source is copied to a disposable snapshot
   in `TMPDIR`, and cargo-mutants runs there with `--in-place
   --config mutants.toml --output <output>`, with the same pinned
   `local/` tools on PATH as `just check`. Only tracked files are
   copied: stage a new file before a run. The run builds in
   `target/mutants/build` of the checkout, on disk: empty when it starts
   and removed when it ends, so no build of mutated code outlives it.
4. **Features**, every scope but `render`. A package is built as its
   steps from the gate build it: cargo-mutants gets `--no-default-features
   --features <package>/<feature>,...` with every feature one of the
   steps of the packages whose tests run (the test packages, else the
   mutated one) turns on, `--all-features` as all they declare. A step's
   features come from its cargo command or its `cargo test --no-run`, else
   from its build group `<package>[<features>]`; a step with none of these
   builds the defaults. The package's single-package `nextest` steps that
   need no probe, producer or build folder add their features too.
5. **Host files**, every scope but `render`, which mutates its two fixed
   files. A `cargo check --locked --all-targets` in the snapshot of the
   packages whose tests run, with those profile-scoped features, lists every
   source file of the mutated packages this host and profile compile. Each
   other `.rs` file under them is excluded and printed:
   `==> Not compiled on this host, left out: <path>`. Paths from
   `cargo mutants --list --json` are also compared by canonical file identity
   and excluded using their original spelling, including `..` from `#[path]`
   modules. Every spelling of a compiled file stays in; a `#[cfg]` item
   inside it is still mutated.

   The other way round, the run refuses before cargo-mutants starts when a
   production source of a mutated package (its library, binaries or
   procedural macro, outside a test profile) is compiled but missing from
   `cargo mutants --list-files --json`, which reads no configuration:
   cargo-mutants follows module declarations and no `include!`, so none
   of that file's mutants would run. The fix is a module declaration.
   `.config/mutants-unlisted.tsv` names the sources the user has let stay
   unlisted for now, one per line: package, path and kind, `included`
   (hand-written, owed a module) or `generated`. The list only shrinks: an
   entry of a mutated package that cargo-mutants lists, or whose file is
   gone, fails the run as stale. Adding an entry is the user's decision.
6. **Baseline**, `package` and `diff`. `just check <host-tiers>
   --skip-tier ... --engine-profile <selector> --step <step>... --log-dir
   <output>/baseline` runs
   every step from the gate of the package and of each test package
   planned on this host, with their producers, timed; `diff` runs it for
   each package it mutates, into that package's output folder. A red
   baseline stops its package and names its step logs. The run locks the
   baseline's build folders until the package ends, so the check leaves them
   for the mutated tests, which reach them through links. cargo-mutants then
   gets those steps' environment from the plan (not `CARGO_TARGET_DIR`) and
   `--timeout` of five times the baseline, at least 120 s. It gets
   `--baseline skip` only when one step the baseline ran built the mutated
   package with the same feature arguments; otherwise cargo-mutants runs
   its own unmutated baseline with those features, and a red one stops the
   package, naming the features. `render` and `sweep` use cargo-mutants' own baseline and
   `mutants.toml`'s timeout (multiplier 5, at least 120 s).
7. **Memory cap and cleanup**, every scope, probed before any baseline
   and again once cargo-mutants ends. On Linux, each test process cargo-mutants starts (its own
   baseline and every mutant) runs in a transient systemd user scope with
   `MemoryMax=8G` and `MemorySwapMax=0`, so a mutant that allocates
   without end kills only its own test, which then fails. The scope is a
   cargo target runner for the host triple, `systemd-run --user --scope
   --quiet --collect -p Delegate=yes -p MemoryMax=8G -p MemorySwapMax=0
   -- acacia-dev-check mutants-runner`, given as
   `--cargo-test-arg=--config ...`: only the `cargo test` that runs the
   tests sees it, so builds and sccache keys don't change. The run prints
   `==> Each test process runs in a systemd user scope, which ends with
   it: ...`.

   On a timeout, cargo-mutants sends one `SIGTERM` to the process group
   it started `cargo test` in and waits for cargo alone, so a process a
   test starts in a group or session of its own would outlive it in its
   scope, beside later mutants. `mutants-runner` leaves that group, runs
   the test binary in a `test` cgroup it makes in the scope and, once the
   test exits or cargo is gone, kills that cgroup through `cgroup.kill`
   and waits until it is empty. It exits with the test's status, or 128
   plus the signal that ended it. It signals nothing else, and refuses
   any cgroup but a `run-*.scope` that holds only itself, with the run's
   `memory.max` and `memory.swap.max`.

   When no scope can be made (`systemd-run ... -- acacia-dev-check
   mutants-runner true` fails):
   - with a finite `/sys/fs/cgroup/memory.max`, as in a CI container,
     the run goes on and prints `==> No systemd user scope for test
     processes; this run is bounded by its cgroup's memory limit, <n> MiB`.
     Nothing cleans up after a test there: a process it starts outside
     cargo's process group outlives a timeout;
   - otherwise it stops before the baseline: it never runs unbounded.

   A test whose scope cannot start fails unrun, and cargo-mutants counts
   its mutant as caught. So a run in scopes that can no longer start one
   once cargo-mutants ends, as when the user's systemd manager dies
   mid-run, is refused with `the systemd user scope stopped working during
   the run: ...` instead of scored. Rerun it once scopes start again.

   cargo gives the runner to rustdoc too (`--test-runtool`), so doctests
   run capped, all in one process. macOS and Windows have no cap, and the
   `package` baseline runs through `just check`, outside it.
8. **Probe build**, every scope, after cargo-mutants and only when a
   counted mutant was missed. In the snapshot, each such mutant's function
   gets a probe, `#[acacia_mutation_probe_<n>]`, an attribute no crate
   defines, after the outer attributes and doc comments of the item that
   cargo-mutants' `outcomes.json` names. The position must start a function
   header after those attributes, including its visibility and qualifiers.
   Then one `cargo check --locked --all-targets --keep-going` of the
   packages whose tests run, with their features, and the files are
   restored. rustc reports a probe only where its `#[cfg]` keeps the
   function: a reported probe leaves the mutant missed, and a silent one
   leaves it out as never compiled, printing `==> Not compiled by the
   run's build, not counted: <mutant>`. A mutant with no function span stays counted and prints
   `==> No function to probe, counted: <mutant>`; it gets no probe. The run
   fails on any other error and on silent probes when a package's library
   failed and cargo checked none of its binaries. A `#[cfg]` inside a compiled function is still counted.

`mutants.toml` never mutates generated bindings, shaders, benchmark
workloads (`src/` `workloads` folders, `workloads.rs`, `*_workload.rs`
and three `workload.rs` modules it names), or `tests/` directories, nor
`Debug` formatting. `testing` modules are mutated.

### Reading outcomes

Every scope ends with:

```
==> Mutation outcomes: <n> caught, <n> missed, <n> timeout, <n> unviable, <n> not compiled, <n> uncounted (<n> equivalent, <n> production, <n> gpu, <n> audio-device), score <x>%; engine profile <label> ([<source>, ]<n> packages); gpu tests <on <adapter>|off (no gpu-tier step for package[; gpu entries uncounted]; host <adapter>)|off (no usable GPU)>; <output>/mutants.out/missed.txt
```

- The score is caught plus timeout over caught plus missed plus timeout:
  a timed-out mutant counts as caught. Unviable mutants (they don't
  build), missed ones the run's build never compiles (`not compiled`)
  and missed ledgered ones (`uncounted`) don't count. A run with no
  mutants, or none that built, was ledgered or went uncompiled, is an
  error, except in a `diff`, where a package whose
  changed lines hold no mutant (tests, comments, left-out files) prints
  `==> No mutants in the changed lines.` and passes, and in a `sweep`,
  where a package with none prints `==> No mutants in this package.` and
  the sweep fails only when no package has one. A run moves the last
  report aside to `mutants.out.old` first, so it never reads it as its
  own.
- **Missed:** no test noticed that change, the run's build compiles it,
  and the mutant is not in the ledger. The failing run names each;
  `missed.txt` lists every missed mutant, not compiled and ledgered ones
  too, with its file, line and replacement.
- **Timeout:** the tests ran over the timeout. It counts as caught: a
  mutant that makes code loop forever can only time out, and a hung test
  fails its suite. The outcomes line still names the count.
- `<output>/mutants.out/` also holds `report.json` (the scored counts,
  engine profile, `gpu_tests`, `gpu_status`, `gpu_adapter`, `gpu_steps`
  and summary line) alongside
  cargo-mutants' `outcomes.json`, `mutants.json` and a log per mutant.
- Every scope, `render` too, passes only when its tests catch every
  counted mutant: a missed one fails the run, and a timed-out one does
  not. The summary always prints (cargo-mutants exits 2 for a miss, 3 for
  a timeout, missed ones or not); the report, not the exit status,
  decides.
