---
name: acacia-change
description: Rules for making any code change in the Acacia repository - worktree and branch, scope, which crate package code lives in, refactors without shims, dependency changes and patches, tests, the crate ARCHITECTURE.md template and rules, commit message and trailer, and the report an agent hands back. Use before editing code, when planning a refactor or crate split, when touching Cargo manifests or dependencies, when writing or updating an ARCHITECTURE.md, and before committing.
---

# Making a change

## Worktree and scope

1. Start from `main` in a worktree of your own:

   ```bash
   git worktree add worktree/<lane> -b <type>/<short-kebab-name> main
   ```

   Branch types and naming come from `CONTRIBUTING.md`.
2. Change only what your brief assigns. If you find another problem, put it
   in your report; don't fix it on this branch.
3. Never commit to `main`, merge, push, or rewrite another agent's branch.

## Where package code lives

- A package's code lives in crates that package lists in
  `crates/acacia-engine-packages/catalog/packages.toml`: its types, systems
  and scripting API, and its C ABI exports in its own `-ffi` crate. A domain
  crate keeps no `mod ffi`.
- One crate belongs to one package. A shared or core crate never names a
  package: a package plugs into it through a registration hook or registry
  that the core crate defines.
- Only the composition roots (acacia-runtime, acacia-build,
  acacia-script-cs, acacia-import, the editor app) name every package.
  Edit `crates/acacia-engine-packages/catalog/{packages,managed-sources}.toml`
  and run `just packages sync --write` instead of hand-editing generated
  feature tables or `PackageSources.props`; scope inner-loop composition
  builds to the narrowest profile via `.agents/skills/acacia-packages/SKILL.md`.

## Refactors and crate splits

A refactor leaves no trace of the old layout:

- When code moves, rewrite every caller to the path that now defines the
  item. Never leave a forwarding module, a `pub use` of the old path, a
  glob re-export, or `#[allow(unused_imports)]` to keep old paths
  compiling.
- Tests move with the code they test, into the crate that owns it. Don't
  open another crate's internals to tests, for example with
  test-support-only visibility such as `test_access!`.
- Delete code the move makes dead instead of keeping it "for later".
- A split is done when the touched crates have zero
  `#[allow(unused_imports)]` and zero glob re-exports of another crate:

  ```bash
  git grep -nE 'allow\(unused_imports\)|pub(\([^)]*\))? use [a-z_]+::.*\*;' -- crates/<touched crates>
  ```

## Dependencies

- Depend on crates.io releases or workspace path crates only.
- A `[patch]`, `[replace]`, git override, vendored fork or file under
  `vendor/` that replaces a dependency's code is a decision to report
  (`AGENTS.md`). Never add one before it is decided.
- If an upstream crate is broken, the affected step stays red. Record the
  crate, version, failure and evidence in your report so the integrator can
  track it, and propose a patch under Decisions if one would fix it. "If
  it's broken, it's broken": don't work around it.
- After any change to a `Cargo.toml` or lockfile, refresh and check every
  lockfile with `just deps lockfiles`. The standalone fixture and sample
  workspaces have their own locks.

## Tests

- Never relax an assert, add a retry, widen a tolerance, skip or ignore a
  test to make a check pass.
- A crate's own tests judge its code. A missed mutant from
  `just prove mutants diff` gets a test in the crate that owns the
  mutated code, through that crate's API: never a test in a dependent,
  never an exclusion in `mutants.toml`, never `#[mutants::skip]`.
- A mutant no host test can catch goes under Decisions in your report,
  with why and its category: `equivalent` (both behave the same for every
  input a caller can give), `production` (a test can catch it only after
  a production change: a clock it cannot inject, an editor host, a guard
  no dependency reaches, a known bug) or `device` (only GPU or audio
  device tests reach it). It enters `.config/mutants-uncounted.tsv` only
  once the user approves that entry.
- Editor checks assert state (revisions, document contents, selection),
  not pixels. Comparing two captures of the editor UI breaks on every
  layout change. Play-vs-player parity tests are the exception: they compare
  the same scene rendered by both hosts.

## Architecture docs

Every crate holds an `ARCHITECTURE.md` beside its `Cargo.toml`: the map of
that crate for agents and people, saying what the crate is, how it is put
together and what must stay true. The root `ARCHITECTURE.md` covers what
spans crates; a crate's file never repeats it.

- Read a crate's `ARCHITECTURE.md` before editing the crate.
- A commit that changes a crate brings its `ARCHITECTURE.md` up to date
  in the same commit: everything the file says stays true of the crate. A
  commit that adds a crate adds its `ARCHITECTURE.md`; a move or split
  updates the file of every crate it touches.
- Before writing one, read the reference example closest to the crate:
  `crates/acacia-core/ARCHITECTURE.md` (a large crate),
  `crates/acacia-vfx/ARCHITECTURE.md` (a domain crate) or
  `crates/acacia-physics3d-ffi/ARCHITECTURE.md` (a C ABI crate).

### Template

```markdown
# <crate name>

<One or two sentences: what the crate is for.>

Package: `<package id>`. Zone: runtime.

## Responsibilities

- What the crate owns.
- What it must not do or depend on.

## Layout

| Module | Responsibility |
|---|---|
| `foo` | ... |

## Key types

- `Type`: its role and how it relates to the others.

## Flow

How control or data moves through the crate.

## Invariants and decisions

1. The invariant or decision, and why it holds.

## Dependencies

- Workspace crates it depends on, and for what.
- Crates it must not depend on.
- Its main dependents.

## Features

- Each Cargo feature that changes what the crate does, and who turns it on.

## Testing

- Where the tests live, their harnesses and fixtures.
- The verifier steps that cover it (`breadth.<crate>`, ...).

## Entry points

- Plugins, registration hooks, C ABI exports, binaries, CLI commands.
```

### Rules

- **Headings:** `# <crate name>` exactly as in `Cargo.toml`, then the `##`
  sections of the template in its order. Every section is required except
  `## Flow` and `## Features`, which are left out when there is no flow
  worth describing or no feature that changes behavior. A required section
  with nothing to say holds the single line `None.`
- **Header line:** the paragraph right after the purpose sentence is
  exactly one line, `Package: <ids>. Zone: <zone>.`
  - `<ids>`: the package ids whose `crates` or `editor_crates` list in
    `crates/acacia-engine-packages/catalog/packages.toml` contains the
    crate, each in backticks, joined with `, ` (several only for crates in
    `ALLOWED_SHARED_CRATES`); `none`, without backticks, when no package
    lists it.
  - `<zone>`: `runtime`, `tooling` or `dev`, as in "Zones" below.
- **Size:** at most 150 lines, scaled to the crate: a small `-ffi`,
  `-shader-aot` or `-derive` crate needs 30 to 60. A large crate groups
  related modules into one `Layout` row to fit. Prose wraps at about 76
  columns; tables may run longer.
- **Content:** what the code can't say by itself: responsibilities,
  boundaries, invariants (including what must never happen), the reasons
  behind decisions, how the pieces fit. Name crates, modules, types,
  functions, features and files; never cite line numbers (`file.rs:123`)
  and never paste code.
- **Paths:** paths inside the crate are relative to it (`src/...`,
  `tests/...`); any other path is from the repository root.
- **Prohibitions:** under "Crates it must not depend on" and in
  Responsibilities, name only rules a check enforces
  (`dependency_contract`, `edge-feature-purity`, ...) or that would create
  a dependency cycle. Never invent a rule.
- **Verifier steps:** `acacia-dev-catalog` generates `breadth.<crate>`;
  crates in `NAMED_STEP_PACKAGES` or `EXCLUDED_PACKAGES`
  (`crates/acacia-dev-catalog/src/rows/breadth/partition.rs`) have no
  breadth step. Extra rows are in
  `crates/acacia-dev-catalog/src/rows/breadth/policy.tsv`, named steps in
  `crates/acacia-dev-catalog/src/rows.rs` and `.config/just/verify/*.just`.
  List the steps that cover the crate, including named steps that run one
  of its tests by exact name, since renaming that test breaks the step.
- **Truth:** every name and claim holds for the code in the worktree.
  Check each against the code; leave out anything you are unsure of.
- **No status wording:** no dates, commit hashes, branch names, plans,
  phases, TODOs or workstream labels, and no "yet", "for now",
  "currently", "today", "will", "planned", "moved", "previously",
  "no longer" or "new" (code names in backticks such as `AssetId::new`
  are fine).
- **No licensing content** and no references to external design
  documents. Never call an API frozen, locked or stable.
- Plain, concise English.

### Zones

- `runtime`: ships in a game. Reachable through normal dependencies from
  `acacia`, `acacia-runtime`, `acacia-runtime-cdylib`, `acacia-boot`,
  `acacia-net-cdylib` or `acacia-http-server-cdylib`, with every feature
  of every workspace crate on, for any target.
- `tooling`: the editor, launcher, CLI, build, import or a
  build-dependency; never in a game. Not `runtime`, but reachable through
  normal or build dependencies from those roots or from a tool's top
  crate: `acacia-cli`, `acacia-editor-app`, `acacia-editor-cdylib`,
  `acacia-editor-mcp`, `acacia-launcher-app` or `acacia-play-child`.
- `dev`: repository tools, tests, fixtures and benchmarks, in no product.
  Reachable from none of them.

This prints the zone of `<crate>`. `cargo tree` builds nothing, so it runs
bare metal on any host. `--target all` keeps crates for other platforms,
such as `acacia-rhi-metal` on Linux, in the graph.

```bash
crate=<crate>
runtime='acacia|acacia-runtime|acacia-runtime-cdylib|acacia-boot|acacia-net-cdylib|acacia-http-server-cdylib'
tools='acacia-cli|acacia-editor-app|acacia-editor-cdylib|acacia-editor-mcp|acacia-launcher-app|acacia-play-child'
deps() { cargo tree --workspace --all-features --target all --prefix none -e "$1" -i "$crate"; }
if deps normal | grep -qE "^($runtime) v"; then echo runtime
elif deps normal,build | grep -qE "^($runtime|$tools) v"; then echo tooling
else echo dev
fi
```

## Commit

- Message form from `CONTRIBUTING.md`: `type(area): what you did`, a body
  that says why, and no emojis.
- End with exactly one trailer line per assisting tool, and nothing else:

  ```
  Assisted-by: <tool>; model=<provider>/<model>
  ```

  Use your real model. `unknown` or `unreported` is not a model. Don't add
  `Co-Authored-By`, session links or other trailers.
- Don't commit `target/`, local editor files or generated output that isn't
  part of the checked-in API surface.

## Report

Hand this back when the work is done or blocked:

```
Branch: <branch> (base <commit>)
Changed: <one line per change>
Runs: <platform and run-steps summary, or CI run id if the user asked> <tiers> --only <filters>: <outcome>
Mutants: <the diff run's outcomes line, or what it printed instead> | no Rust change
Red: <step id>: <regression|flake|environment|upstream>: <evidence path>
Decisions: none | <decision>: <what you proposed>: <the answer, or pending>
Exceptions: none | <rule>: <why>: <who approved>
Model: <provider>/<model>
```

Every action listed under Decisions to report in `AGENTS.md` goes under
Decisions. Anything that bends a rule in this skill or in `AGENTS.md` goes
under Exceptions, even if you think it's harmless.

Before writing the report, verify the change with the acacia-verify skill
(`.agents/skills/acacia-verify/SKILL.md`).
