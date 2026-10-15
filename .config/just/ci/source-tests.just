[private]
_test-source-layouts:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    temporary=$(mktemp -d)
    trap 'rm -rf "$temporary"' EXIT
    export GIT_AUTHOR_NAME=fixture GIT_AUTHOR_EMAIL=fixture@example.invalid GIT_COMMITTER_NAME=fixture GIT_COMMITTER_EMAIL=fixture@example.invalid
    for repository in root dependency; do
        git init --quiet --template= "$temporary/$repository"
        printf source >"$temporary/$repository/file"
        git -C "$temporary/$repository" add file
        git -C "$temporary/$repository" -c core.hooksPath=/dev/null commit --quiet -m fixture
    done
    ci _snapshot "$temporary/root" "$temporary/plain.tar" >/dev/null
    ordinary=$(git -C "$temporary/root" rev-parse HEAD)
    git -C "$temporary/root" -c protocol.file.allow=always submodule add --quiet "$temporary/dependency" nested/dependency
    if ci _snapshot "$temporary/root" "$temporary/staged.tar" worktree >"$temporary/error" 2>&1; then die 'staged gitlink was omitted'; fi
    git -C "$temporary/root" -c core.hooksPath=/dev/null commit --quiet -am submodule
    for state in initialized uninitialized; do
        [[ $state != uninitialized ]] || git -C "$temporary/root" submodule deinit --force --all >/dev/null
        for mode in commit worktree; do
            if ci _snapshot "$temporary/root" "$temporary/$state-$mode.tar" "$mode" >"$temporary/error" 2>&1; then die "submodule snapshot accepted: $state $mode"; fi
            [[ ! -f $temporary/$state-$mode.tar ]] || die 'incomplete source archive was published'
        done
    done
    ci _snapshot "$temporary/root" "$temporary/historical.tar" commit "$ordinary" >/dev/null
    [[ $(tar -xOf "$temporary/historical.tar" source/file) == source ]]
