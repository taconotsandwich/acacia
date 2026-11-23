---
name: acacia-red
description: Triage for a failing Acacia verifier step or CI run - classify it as regression, flake, environment or upstream breakage, and fix it within the allowed moves. Use when a check, CI run or row is red, flaky or timing out.
---

# Triage a red

Classify before you change anything. The class decides the fix, and the
report names it.

## Read the evidence first

- The step's own log: `~/.local/state/acacia-ci/runs/<id>/results/<attempt>/steps-<n>/<step id>.log`,
  where `<n>` is the iteration.
- The workload log beside it, `workload-<n>.log`, and `result.json` for
  the outcome, peak memory and sampled disk.
- `just ci logs <id>` prints the retained logs.

## Classes

### Regression

The step passed before a change and fails after it.

- Find the change: rerun only that step at the suspect revisions.

  ```bash
  just ci submit --source commit --revision <rev> --tier <tier> --only <step id>
  ```

- Fix the cause in code. If the cause is in another agent's lane, report
  it rather than editing their branch.

### Flake

The same revision both passes and fails.

1. Reproduce it: run the step at least 20 times on one revision, and
   record the failure rate.

   ```bash
   just ci submit --source commit --revision <rev> --tier <tier> --only <step id> --iterations 20
   ```
2. Find the root cause: an ordering race, an unsettled first use, a
   shared resource, or a timing assumption.
3. Fix the cause, then show 30 passes in a row (`--iterations 30`).

A flake is never fixed by a retry, a sleep, a wider tolerance or a relaxed
assert.

### Environment

The code is fine; the run's environment isn't.

- Vendored native sources missing or stale: `just vendor`.
- Wrong place: a Linux build or check that ran bare metal instead of in
  the container or on the CI isn't valid evidence. Rerun it the Linux way.
- The step outgrows the machine's saved worker size. The evidence is an
  OOM kill, an eviction or a full disk in `result.json` or the workload log.
  Resubmit that step with a larger `--memory-mib` or `--disk-mib` and say
  so in the report. Never change the machine's saved CI settings.
- On macOS and Windows, an OOM under the machine's `local/check.env`
  ratio is reported to the integrator. Don't change the ratio.
- The cluster itself is broken (image missing, nodes not ready): report it
  to the integrator, who owns the lifecycle.

### Upstream

A dependency is broken: a crates.io release, a driver or a toolchain bug.

- The step stays red. "If it's broken, it's broken."
- Report the crate or component, version, failing step, and the evidence
  that the defect is upstream (for example, the failure reproduces with
  the unmodified dependency, or upstream's own issue).

## Never a fix

- `[patch]`, vendored forks or dependency overrides
- Exemptions, allowlists or skipping the step for one platform
- Relaxed asserts, wider tolerances, retries, sleeps, `#[ignore]`
- A longer timeout without a measurement showing the step needs it on
  that platform
- Comparing pixels where the check should compare state

If the only remaining options are on this list, stop and report.
