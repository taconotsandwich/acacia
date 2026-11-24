---
name: acacia-ci
description: Uses Acacia's shared local CI - submitting scoped runs from a worktree or commit, choosing tiers, iterations and resources, watching, reading logs and evidence, cancelling your own runs, and, for the integrator only, the cluster lifecycle and health routine. Use when submitting or checking CI runs, reading CI evidence, or asked for CI status.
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
`just check`, as the acacia-verify skill describes.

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
  Linux tiers: `any host dev-only-host linux web no-std`.
- **`--only`** keeps the steps whose id contains the text. A run whose
  filters select no step fails at planning, so pick filters that exist in
  the tier.
- **`--command`** runs your own step list in one worker, for example
  `--command just check <tiers> --only <filter> --keep-going --log-dir /output/steps-0`.
  The acacia-verify skill's `covering.sh` submits this form. A run's
  outcome is the command's exit status. When you chain commands in
  `sh -c`, exit non-zero if any of them failed, or a failed command shows
  as a passed run.
- **`--iterations <n>`** repeats the workload, for flakes.
- **Resources:** leave `--cpus`, `--memory-mib` and `--disk-mib` unset; the
  saved worker size applies. Add one only when a run's evidence shows that
  size is too small (OOM kill, eviction, full disk), and say so in your
  report.
- **Android:** `--tier android` runs alone, with no `--only` or
  `--command`, and needs a cluster started with KVM.

Submit prints the run spec; the run id is its `id` field. Keep every id
you submit; your report lists them.

### Several sessions at once

Every session on this machine shares one queue and one run list. Take
only your share of it:

- **One run in flight:** keep one run in flight per agent. Cancel a run
  you no longer need before you submit the next one.
- **Not for light runs:** single-crate builds, lints, format, tests and
  the repo checks run bare metal (the acacia-verify skill), never on the
  CI.
- **No polling:** wait once with `just ci wait <id>` and read the result
  when it ends. Don't loop over `status` or `logs`, and don't stream
  `--follow` into your context.
- **Spawned agents:** an agent that spawns other agents is responsible for
  their runs too. When it stops them, it cancels every run they left
  queued or running.
- **Snapshots:** submit from your own worktree. `--source worktree`
  snapshots whatever the tree holds at that moment. If another session
  might be editing the same tree, commit first and submit `--source commit`.
- **Your runs:** your runs are the ids `submit` printed for you.
  - `covering.sh` names its runs after your branch:
    `<branch>-<UTC time>-<random>`.
  - When you submit a single run by hand, pass `--name` in the same form.
  - Read anyone's `status` and `logs`, but cancel and clean up only your
    own ids.
- **Coordinator recipes:** the coordinator runs the CI recipes of the
  checkout that started the cluster. While the cluster runs, nobody edits
  `.config/just/ci/` or switches branches in that checkout. Test changes to
  CI recipes from your own worktree with the CI's own test steps.

### Follow a run

| Command | Does |
|---|---|
| `just ci status <id>` | Queue state, attempts, outcome |
| `just ci wait <id> --follow` | Streams the logs until the run ends |
| `just ci logs <id>` | Prints the retained logs |
| `just ci collect <id>` | Retains the evidence and publishes its receipt |
| `just ci cancel <id>` | Cancels queued or running work, keeping evidence. **Your own runs only.** |
| `just ci cleanup <id>` | Removes the run's execution objects after checking its evidence. **Your own runs only.** |

### Read the evidence

Each run lives in `~/.local/state/acacia-ci/runs/<id>/`. Its attempt
folder `results/<attempt>/` holds:
- `result.json`: outcome, peak memory and sampled disk;
- `workload-<n>.log`;
- one log per step in `steps-<n>/`.

See [references/cluster.md](references/cluster.md) for the full layout.

## For the integrator only

Other sessions' runs depend on the cluster, so only the integrator changes
its lifecycle. It does so only when no run from any session is queued or
running; `just ci drain` waits for all of them.

| Command | Does |
|---|---|
| `just ci up` | Starts the cluster with this machine's saved settings. Sizing options change those settings: the user's call. |
| `just ci down` | Removes idle nodes after retaining results. The registry and cache survive. |
| `just ci image <local-image>` | Publishes the worker, KDE and Android images by digest. |
| `just ci drain` | Waits until every submitted run is retained and cleaned. |
| `just ci stage ...` | Staging deployments. |

- The coordinator runs the CI recipes of the checkout that started the
  cluster. After merging changes under `.config/just/ci/`, drain, then
  restart from `main`'s checkout.
- **Health routine**, at integration time or when asked for CI status:
  1. List the latest run per tier and its outcome.
  2. Classify every red with the acacia-red skill.
  3. Open one lane per real red. A red with no lane is a red nobody owns.
- Before removing any worktree, copy the evidence its runs or checks left
  in its `target/`. `git worktree remove` deletes ignored files.
