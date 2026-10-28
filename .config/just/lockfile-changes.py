"""Report registry/git package version moves across tracked Cargo.lock files."""

import subprocess
import sys
import textwrap
import tomllib
from pathlib import Path


def git(*args: str) -> str:
    return subprocess.run(
        ["git", *args], check=True, capture_output=True, text=True
    ).stdout


def commit(revision: str) -> str:
    return git("rev-parse", "--verify", "--end-of-options", f"{revision}^{{commit}}").strip()


def packages(text: str) -> dict[str, set[str]]:
    result: dict[str, set[str]] = {}
    for package in tomllib.loads(text).get("package", []):
        if "source" in package:
            result.setdefault(package["name"], set()).add(package["version"])
    return result


def read(path: str, revision: str | None) -> str:
    if revision is None:
        try:
            return Path(path).read_text(encoding="utf-8")
        except FileNotFoundError:
            return ""
    if not git("ls-tree", "--name-only", revision, "--", path).strip():
        return ""
    return git("show", f"{revision}:{path}")


def report(base: str, revision: str | None) -> None:
    union: dict[str, set[tuple[str, str]]] = {}
    locks = git("ls-files", "-z", "--", "*Cargo.lock").split("\0")
    for lock in filter(None, locks):
        old = packages(read(lock, base))
        new = packages(read(lock, revision))
        moves: list[str] = []
        for name in sorted(old.keys() | new.keys()):
            before = old.get(name, set())
            after = new.get(name, set())
            if before == after:
                continue
            removed = ",".join(sorted(before - after)) or "(new)"
            added = ",".join(sorted(after - before)) or "(removed)"
            moves.append(f"  {name} {removed} -> {added}")
            union.setdefault(name, set()).add((removed, added))
        if moves:
            print(f"=== {lock}")
            print("\n".join(moves))

    print("=== all locks")
    summary: list[str] = []
    for name, moves in sorted(union.items()):
        for removed, added in sorted(moves):
            print(f"  {name} {removed} -> {added}")
            if removed == "(new)":
                summary.append(f"{name} {added} (new)")
            elif added == "(removed)":
                summary.append(f"{name} {removed} (removed)")
            else:
                summary.append(f"{name} {removed.replace(',', ' and ')} to {added}")
    print("=== summary")
    if summary:
        print(textwrap.fill(", ".join(summary) + ".", width=72, break_on_hyphens=False))
    else:
        print("No package version changes.")


def main() -> None:
    if len(sys.argv) != 3:
        raise ValueError("expected base revision and optional comparison revision")
    root = git("rev-parse", "--show-toplevel").strip()
    if Path.cwd() != Path(root):
        raise ValueError("run from the repository root")
    report(commit(sys.argv[1]), commit(sys.argv[2]) if sys.argv[2] else None)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        sys.exit(str(error))
