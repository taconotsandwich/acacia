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
  same commit.
- Build and check bare metal on every platform, scoped to your change,
  only through the repo's entry points:
  - **Light runs:** single-crate builds, narrow engine-profile or
    package-scoped builds (never `full` in inner loops; see the
    acacia-packages skill), lint, format and the repo checks in the
    acacia-check skill.
  - **The covering check** runs through `just check` and `just plan`,
    with the steps and tiers that cover the change.
  - Bare-metal runs use the host profile, with the machine's ratio from
    `local/check.env`.
- Every change to Rust source runs `just prove mutants diff`, which
  judges it by the tests of the crates that own the changed lines. Each
  missed mutant gets a test in the crate that owns the mutated code. A
  mutant no host test can catch goes in your report with why and its
  category (equivalent, production or device); its ledger entry is a
  decision to report.
- The shared local CI runs only when the user explicitly asks for a CI
  run.
- Never hand-set jobs, CPUs, memory or disk. Never change a machine's
  `local/check.env` or saved CI settings.
- Git rules are in `CONTRIBUTING.md`. The only commit trailer is its
  `Assisted-by: <tool>; model=<provider>/<model>` line, with your real model.

## Hard rules

- No forwarding modules, glob re-exports or `#[allow(unused_imports)]`. A
  move rewrites every caller. Tests move with the code they test.
- No relaxed asserts, retries or skipped tests. No `#[mutants::skip]`,
  and no mutation exclusion for code a test could judge.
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
- Adding, removing or upgrading a dependency.
- Patching a dependency: `[patch]`, `[replace]`, a git override or a
  vendored fork. Until it is decided, a broken upstream stays red.
- Adding or changing any doc other than an `ARCHITECTURE.md`, with
  `docs/`, `AGENTS.md`, `CONTRIBUTING.md` and the skills among them.
- An entry in `.config/mutants-uncounted.tsv`.
- Accepting a license for a toolchain or dependency download.

## Sharing the CI

These rules apply when the user has asked for a CI run.

- The local CI is shared by every session on this machine. Submit runs
  scoped to your change with `--only`, from your own worktree.
- Cancel and clean up only runs you submitted.
- No background process runs the queue. Each `just ci wait` and
  `just ci drain` moves every run on this machine forward with the CI
  recipes of the checkout it runs from, so test CI recipe changes with the
  CI's own test steps before you wait with them.
- The cluster lifecycle (`up`, `down`, `image`, `drain`, `stage`) belongs
  to the integrator. Other agents' runs depend on it.

## Boundaries

- Never push, merge or move `main`. The integrator merges; the user decides
  every push.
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
- When running, adding or reading acceptance scenarios: read
  `.agents/skills/acacia-acceptance/SKILL.md`.
- When running `just coverage` or reading a coverage report: read
  `.agents/skills/acacia-coverage/SKILL.md`.
- When running `just prove` (mutants, miri, kani) or reading its outcomes:
  read `.agents/skills/acacia-prove/SKILL.md`.
- When running `just bench` or adding a benchmark: read
  `.agents/skills/acacia-bench/SKILL.md`.
