---
name: acacia-integrate
description: Brings finished lanes onto main in the Acacia repository - diff and trailer audit, a no-fast-forward merge, lockfile refresh, covering CI runs on the merged result, worktree cleanup, the CI health routine, and the push gate. Use only as the integrator when merging lane branches, preparing main for a push, or cleaning up branches and worktrees.
---

# Integrating lanes

The integrator is the one agent that merges. Lane agents never do. The
user decides every push.

## 1. Brief the lanes

Give every lane agent:
- the goal;
- its branch, worktree and base;
- the scope (crates or files);
- the skills to read (`AGENTS.md` lists them);
- the checks you expect;
- a reminder: no push, merge, `main` or cluster lifecycle;
- the report template from the acacia-change skill.

## 2. Take a lane

When a lane reports done:

1. **Audit the diff** against `main`:

   ```bash
   git diff main...<lane> -- '*Cargo.toml' | grep -nE '^\+\s*\[(patch|replace)'
   git diff --name-only main...<lane> -- vendor/
   git diff main...<lane> | grep -nE '^\+.*(allow\(unused_imports\)|pub(\([^)]*\))? use [a-z_]+::.*\*;|test_access!)'
   ```

   - A dependency patch, a vendored override or a shim goes back to the
     lane. Don't merge it and fix it after.
   - Cross-crate `test_access!` goes back too: tests move with the code
     they test.
2. **Audit the trailers:** every commit has only
   `Assisted-by: <tool>; model=<provider>/<model>` lines, with a real model.

   ```bash
   git log --format='%h %s%n%(trailers)' main..<lane>
   ```

   No `Co-Authored-By`, no session links, no `model=unknown` or
   `unreported`. Fix them with a message-only rewrite of the lane before
   merging.
3. **Merge** the lane as it is, without rebasing it, in a worktree
   detached at `main`:

   ```bash
   git merge --no-ff -m "Merge branch '<lane>'" <lane>
   ```

4. **Lockfiles:** if the lane touched any manifest or lockfile, run
   `just deps lockfiles` on the merge.
5. **Covering run:** run the acacia-check skill's `covering.sh` on the
   merge. It must pass before `main` moves.
6. **Move `main`** to the merge: `git merge --ff-only <merge>` on `main`.

## 3. Keep history clean

- Hacks never enter history. If a lane needs a correction, rewrite the
  lane's own commits; don't merge it and land a fix on top.
- Once `main` has moved, a rewrite of `main` breaks every branch based on
  it. Rewrite `main` only when the user asks. Afterwards, tell every lane
  to rebase with `git rebase --onto main <old main> <branch>`.

## 4. Clean up

- Before `git worktree remove`, copy any evidence in the worktree's
  `target/`, such as run logs and step folders. Removing the worktree
  deletes ignored files.
- Delete a lane branch only once it's merged (`git branch --merged main`).
  Never delete an unmerged branch without the user.

## 5. CI health

At integration time, or when asked for CI status:

1. List the latest run per tier and its outcome (the acacia-ci skill,
   `.agents/skills/acacia-ci/SKILL.md`).
2. Classify every red with the acacia-red skill.
3. Open one lane per real red. A red with no lane is a red nobody owns.

## 6. Push gate

`main` is pushed only when all of these hold on the exact commit:

- an unscoped run of the default Linux tiers is green
  (`just ci submit --source commit --revision <commit>`);
- the `windows` tier is green bare metal on a Windows machine
  (`just check windows` there);
- the `android` tier is green (`just ci submit --source commit --revision <commit> --tier android`);
- the user says push.

Report the run ids and outcomes, and wait for the user.
