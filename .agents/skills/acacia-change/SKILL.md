---
name: acacia-change
description: Rules for making any code change in the Acacia repository - worktree and branch, scope, which crate package code lives in, refactors without shims, dependency changes without patches, tests, commit message and trailer, and the report an agent hands back. Use before editing code, when planning a refactor or crate split, when touching Cargo manifests or dependencies, and before committing.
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
- Never add `[patch]`, `[replace]`, git overrides, vendored forks or files
  under `vendor/` that replace a dependency's code.
- If an upstream crate is broken, the affected step stays red. Record the
  crate, version, failure and evidence in your report so the integrator can
  track it. "If it's broken, it's broken": don't work around it.
- After any change to a `Cargo.toml` or lockfile, refresh and check every
  lockfile with `just deps lockfiles`. The standalone fixture and sample
  workspaces have their own locks.

## Tests

- Never relax an assert, add a retry, widen a tolerance, skip or ignore a
  test to make a check pass.
- Editor checks assert state (revisions, document contents, selection),
  not pixels. Comparing two captures of the editor UI breaks on every
  layout change. Play-vs-player parity tests are the exception: they compare
  the same scene rendered by both hosts.
- Don't add a new CI step. If a check misses a bug that actually happened,
  extend the existing step that owns that area.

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
Runs: <CI run id, or platform and run-steps summary> <tiers> --only <filters>: <outcome>
Red: <step id>: <regression|flake|environment|upstream>: <evidence path>
Exceptions: none | <rule>: <why>: <who approved>
Model: <provider>/<model>
```

Anything that bends a rule in this skill or in `AGENTS.md` goes under
Exceptions, even if you think it's harmless.

Before writing the report, verify the change with the acacia-verify skill
(`.agents/skills/acacia-verify/SKILL.md`).
