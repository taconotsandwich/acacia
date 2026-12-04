---
name: acacia-red
description: Triage for a failing Acacia verifier step or CI run - classify it as regression, flake, environment or upstream breakage, and fix it within the allowed moves. Use when a check, CI run or row is red, flaky or timing out.
---

# Triage a red

Classify before you change anything. The class decides the fix, and the
report names it.

## Read the evidence first

Read the failing step's own log, then the run's outcome, peak memory and
disk. For a CI run they are under the run's evidence folder (the acacia-ci
skill, `.agents/skills/acacia-ci/SKILL.md`); for a bare-metal run, in the
log dir the run was given (the acacia-check skill,
`.agents/skills/acacia-check/SKILL.md`).

## Classes

### Regression

The step passed before a change and fails after it.

- Find the change: rerun only that step at each suspect revision, as a
  scoped bare-metal run of that commit (acacia-check).

- Fix the cause in code. If the cause is in another agent's lane, report
  it rather than editing their branch.

### Flake

The same revision both passes and fails.

1. Reproduce it: run the step at least 20 times on one revision, and
   record the failure rate (on a CI run the user asked for, the acacia-ci
   skill's iterations).
2. Find the root cause: an ordering race, an unsettled first use, a
   shared resource, or a timing assumption.
3. Fix the cause, then show 30 passes in a row.

A flake is never fixed by a retry, a sleep, a wider tolerance or a relaxed
assert.

### Environment

The code is fine; the run's environment isn't.

- Vendored native sources missing or stale: `just vendor`.
- Wrong place: a covering check that didn't run bare metal through
  `just check` isn't valid evidence, unless it is a CI run the user asked
  for. Rerun it bare metal.
- On a CI run the user asked for, the step outgrows the machine's saved
  worker size. The evidence is an OOM kill, an eviction or a full disk in
  `result.json` or the workload log. Resubmit that step with more memory
  or disk (the acacia-ci skill's resources) and say so in the report.
  Never change the machine's saved CI settings.
- An OOM in a bare-metal run, under the machine's `local/check.env`
  ratio, is reported to the integrator. Don't change the ratio.
- The cluster itself is broken (image missing, nodes not ready): report it
  to the integrator, who owns the lifecycle.

### Upstream

A dependency is broken: a crates.io release, a driver or a toolchain bug.

- The step stays red. "If it's broken, it's broken."
- Report the crate or component, version, failing step, and the evidence
  that the defect is upstream (for example, the failure reproduces with
  the unmodified dependency, or upstream's own issue).

## A red under mutation

`just prove mutants diff` and `package` need the package's tests green
before any mutant: cargo-mutants' own unmutated pass in `diff`, the
package's breadth or own test steps in `package`. A red there means no mutation result is
true yet. Classify it with the classes above and fix it first; if it is
outside your lane, stop and report it, with the mutation run left
undone and named in the report. A test whose outcome depends on which
tests ran before it is a flake: it catches and misses mutants at random.

## Never a fix

- `[patch]`, vendored forks or dependency overrides, until the user
  decides one (a decision to report in `AGENTS.md`)
- Exemptions, allowlists or skipping the step for one platform
- Relaxed asserts, wider tolerances, retries, sleeps, `#[ignore]`
- A longer timeout without a measurement showing the step needs it on
  that platform
- Comparing pixels where the check should compare state

If the only remaining options are on this list, stop and report.
