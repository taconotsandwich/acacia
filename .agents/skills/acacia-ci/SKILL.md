---
name: acacia-ci
description: Uses Acacia's shared local CI - submitting scoped runs from a worktree or commit, choosing tiers, iterations and resources, watching, reading logs and evidence, cancelling your own runs, and, for the integrator only, the cluster lifecycle. Use only when the user explicitly asks for a CI run or for CI status: submitting or checking that run, or reading its evidence.
---

# The shared local CI

The CI runs on this machine for every agent at once:
- Each `just ci submit` captures an immutable snapshot of the submitter's
  files.
- Admission shares the workers between submissions.
- One reconciler owns each run, so a busy run never blocks another agent's
  run.

Worker count and size are this machine's own settings. They were saved
when the cluster was started, and every submission uses them unless told
otherwise.

The workers are Linux containers, so the CI covers the Linux tiers. The
`macos` and `windows` tiers run bare metal on those machines through
`just check`, as the acacia-check skill describes.

## For every agent

### Submit

```bash
just ci submit --root <worktree> --source worktree|commit [--revision <rev>] \
    [--tier <tier>]... [--only <filter>]... [--iterations <n>] [--deadline <seconds>] \
    [--command <argv>...]
```

- **`--source worktree`** snapshots tracked files as they are now,
  including uncommitted edits. Untracked files are left out, so a new file
  is missing from the run: commit first and use `--source commit`.
  **`--source commit --revision <rev>`** snapshots a commit; the default is
  `HEAD`.
- **`--tier`** with no `--command`: one tier gives one run; several tiers
  give one run each, sharing one snapshot. No `--tier` selects the default
  Linux tiers: `any any-dev-only-host host dev-only-host linux web no-std`.
- **`--only`** matches by substring: it keeps every step whose id
  contains the text, so it cannot isolate a crate whose name prefixes
  others. A run whose filters select no step fails at planning, so pick
  filters that exist in the tier.
- **`--command`** runs your own step list in one worker, for example
  `--command just check <tiers> --step <id> --keep-going --log-dir /output/steps-0`
  or `--command just check <tiers> --covering <path> --keep-going --log-dir /output/steps-0`.
  A run's outcome is the command's exit status. When you chain commands in
  `sh -c`, exit non-zero if any of them failed, or a failed command shows
  as a passed run.
- **`--iterations <n>`** repeats the workload, for flakes.
- **Resources:** leave `--cpus`, `--memory-mib` and `--disk-mib` unset. Add
  one only when a run's evidence shows that size is too small (an OOM
  kill, an eviction or a full disk in `result.json` or the workload log),
  and say so in your report.
- **Android:** `--tier android` runs alone, with no `--only` or
  `--command`, and needs a cluster started with KVM.

Submit prints the run spec; the run id is its `id` field. Keep every id
you submit; your report lists them.

### Several sessions at once

Every session on this machine shares one queue and one run list. Take
only your share of it:

- **Not for light runs:** single-crate builds, lints, format, tests and
  the repo checks run bare metal (the acacia-check skill), never on the
  CI.
- **Scope:** submit runs scoped to your change, except an Android run
  (**Android** above). `--only` matches by substring and cannot isolate
  a crate whose name prefixes others; pass `--step <id>` or
  `--covering <path>` to `just check` via `--command` for exact scoping.
- **No polling:** wait once with `just ci wait <id>` and read the result
  when it ends. Don't loop over `status` or `logs`, and don't stream
  `--follow` into your context.
- **Spawned agents:** an agent that spawns other agents is responsible for
  their runs too. When it stops them, it cancels every run they left
  queued or running.
- **Snapshots:** submit from your own worktree. If another session might
  be editing the same tree, commit first and submit `--source commit`.
- **Your runs:** your runs are the ids `submit` printed for you.
  - Name each run after your branch with `--name`:
    `<branch>-<UTC time>-<random>`.
  - Read anyone's `status` and `logs`, but cancel and clean up only your
    own ids.
- **Queue recipes:** nothing runs in the background. Each `just ci wait`
  and `just ci drain` moves every run on this machine forward, with the CI
  recipes of the checkout it runs from. Test changes to CI recipes with the
  CI's own test steps before you wait with them.

### Follow a run

| Command | Does |
|---|---|
| `just ci status <id>` | Queue state, attempts, outcome |
| `just ci wait <id> --follow` | Streams the logs until the run ends |
| `just ci logs <id>` | Prints the retained logs |
| `just ci collect <id>` | Retains the evidence and publishes its receipt |
| `just ci cancel <id>` | Cancels queued or running work, keeping evidence |
| `just ci cleanup <id>` | Removes the run's execution objects after checking its evidence |

### Read the evidence

Each run lives in `~/.local/state/acacia-ci/runs/<id>/`. See
[references/cluster.md](references/cluster.md) for what its attempt folder
`results/<attempt>/` holds.

## For the integrator only

Other sessions' runs depend on the cluster, so only the integrator changes
its lifecycle. It does so only when no run from any session is queued or
running; `just ci drain` waits for all of them.

| Command | Does |
|---|---|
| `just ci up` | Starts the cluster with this machine's saved settings. Sizing options change those settings: the user's call. |
| `just ci down` | Removes idle nodes after retaining results. The registry and cache survive. |
| `just ci image <local-image>` | Publishes the worker, KDE and Android images by digest. |
| `just ci drain` | Moves every submitted run forward until it is retained and cleaned. |
| `just ci stage ...` | Staging deployments. |
