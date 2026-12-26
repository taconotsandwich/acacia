# Acacia agent instructions

Acacia is a game engine and editor in Rust with C# scripting. These rules
apply to every agent in every harness. The skills under `.agents/skills/`
hold the detail; the index at the end says when to read each one.

## Layout

- `crates/` holds every Rust package.
- `.config/just/` holds the recipes: `verify/` declares the verifier steps
  and their tiers, `ci/` runs the shared local CI.
- `containers/` holds the container entry points, `containers/fedora/run`
  among them.
- `ARCHITECTURE.md` at the root and in every crate maps the code. The root
  file covers what spans crates; each crate's file covers that crate.

## Working

- Work in your own worktree under `worktree/`, on your own branch. Other
  agents work in parallel in theirs.
- Read a crate's `ARCHITECTURE.md` before editing the crate. A commit
  that changes a crate brings its `ARCHITECTURE.md` up to date in the
  same commit: everything the file says stays true of the crate. A commit
  that adds a crate adds its `ARCHITECTURE.md`; a move or split updates
  the file of every crate it touches.
- Build and check bare metal on every platform, scoped to your change,
  only through the repo's entry points:
  - **Light runs:** single-crate builds, narrow engine-profile or
    package-scoped builds (see the acacia-packages skill), lint, format
    and the repo checks in the acacia-check skill.
  - **The covering check** runs through `just check` and `just plan`,
    with the steps and tiers that cover the change.
- Every build and check runs at `core`, the default of every entry
  point, or names the comma list of the engine packages the change is in
  with `--engine-profile`. `full` belongs only to the release install and
  the CI recipes that name it; never use it, a derived profile or a whole
  tier for development. A check that needs more scope is raised with the
  integrator before it runs.
- Rust builds, tests and clippy name their crates with `-p`: no
  `--workspace` or `--all-features` run.
- A long command runs in the background and its end is waited for. Never
  watch its log with sleep or until loops.
- Every change to Rust source runs `just prove mutants diff`. Each missed
  mutant gets a test in the crate that owns the mutated code, through
  that crate's API: never a test in a dependent.
- The shared local CI runs only when the user explicitly asks for a CI
  run.
- Hand-set jobs, CPUs, memory or disk only when the user asks, or for a
  CI run's resources as the acacia-ci skill allows. `local/check.env` is
  optional (defaulting to the 1:2 ratio when absent); never change a
  machine's `local/check.env` or saved CI settings.
- Git rules, the commit trailer among them, are in `CONTRIBUTING.md`.

## Hard rules

- Never write your own wheel: always reuse what the project has. Before
  adding a mechanism, find the engine system that already does it (events,
  input, audio, rendering, the ECS and node model, and every crate in
  `crates/`) and build on it. A gap in that system is fixed in that
  system, never by a parallel one in your crate.
- No forwarding modules, `pub use` of an old path, glob re-exports or
  `#[allow(unused_imports)]`. A move rewrites every caller to the path
  that now defines the item. Tests move with the code they test, into the
  crate that owns it.
- No relaxed asserts, wider tolerances, retries, or skipped or ignored
  tests. No `#[mutants::skip]`, and no mutation exclusion for code a test
  could judge.
- No intermediate content in any comment, in code, config or recipes: no
  history of a change, progress or session notes, run ids, commit hashes
  or notes to a reviewer. A comment says what the code is and why.
- JavaScript tooling uses npm and node.

## Decisions to report

These land only once decided. When your work reaches one, stop and raise
it with the integrator: what you propose and why. The integrator brings it
to the user. List each under Decisions in your report.

- Adding, removing or changing a verifier step or tier.
- Designing, redesigning or changing a system's public API: Rust, C# or
  C ABI. The acacia-api skill says what the proposal holds.
- Bumping any schema, format or ABI version: all versions stay `0` unless
  explicitly approved; update content and manifests at `0`.
- Adding, removing or upgrading a dependency.
- Patching a dependency: `[patch]`, `[replace]`, a git override, a
  vendored fork or a file under `vendor/` that replaces a dependency's
  code. Until it is decided, a broken upstream stays red.
- Adding or changing any doc other than an `ARCHITECTURE.md`, with
  `docs/`, `AGENTS.md`, `CONTRIBUTING.md` and the skills among them.
- An entry in `.config/mutants-uncounted.tsv`.
- Adding, removing or changing an entry in any `.gitignore`.
- Accepting a license for a toolchain or dependency download.

## Boundaries

- Never push, merge or move `main`. The integrator merges; the user decides
  every push.
- Never rewrite another agent's branch.
- Report anything that breaks a rule here. Never work around it quietly.

## Skills index

Read the skill before acting in that situation. Workflow skills say when
and why; tool skills say how to run a tool and read its result.

### Workflow

- Before editing code, planning a refactor or crate split, touching Cargo
  manifests, writing or updating an `ARCHITECTURE.md`, or committing: read
  `.agents/skills/acacia-change/SKILL.md`.
- Before adding, renaming or reviewing a public Rust, C# or C ABI name, or
  designing a system's API: read `.agents/skills/acacia-api/SKILL.md`.
- Before writing or reviewing engine Rust in `crates/`, above all C ABI
  exports, untrusted input, schedules, per-frame systems, threads and
  Cargo features: read `.agents/skills/acacia-antipatterns/SKILL.md`.
- Before committing, after rebasing, or when asked whether a change passes:
  read `.agents/skills/acacia-verify/SKILL.md`.
- When a check, CI run or row is red, flaky or timing out: read
  `.agents/skills/acacia-red/SKILL.md`.
- Only as the integrator, when merging lane branches, preparing `main` for
  a push, cleaning up branches and worktrees, or asked for CI health: read
  `.agents/skills/acacia-integrate/SKILL.md`.

### Tools

- When running `just check`, `just plan`, `just lint` or `just deps
  lockfiles`, or reading their output: read
  `.agents/skills/acacia-check/SKILL.md`.
- When running `just packages` or `just bundle`, scoping a build by
  engine profile or package list, or touching `packages.toml` or
  `managed-sources.toml`: read `.agents/skills/acacia-packages/SKILL.md`.
- Only when the user explicitly asks for a CI run, to submit, watch or
  read it: read `.agents/skills/acacia-ci/SKILL.md`.
- When running `just coverage` or reading a coverage report: read
  `.agents/skills/acacia-coverage/SKILL.md`.
- When running `just prove` (mutants, miri, kani) or reading its outcomes:
  read `.agents/skills/acacia-prove/SKILL.md`.
- When running `just bench` or adding a benchmark: read
  `.agents/skills/acacia-bench/SKILL.md`.
