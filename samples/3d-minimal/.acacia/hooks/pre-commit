#!/bin/sh
# Acacia pre-commit hook: validate node files before committing.

if ! command -v acacia >/dev/null 2>&1; then
    echo "error: 'acacia' CLI not found. Install it to commit node files."
    echo "       https://github.com/acacia-engine/acacia"
    exit 1
fi

exit_code=0
for file in $(git diff --cached --name-only --diff-filter=ACM | grep '\.acacia$'); do
    if ! acacia merge-tool "$file" "$file" "$file" 2>/dev/null; then
        echo "error: node file failed validation: $file"
        exit_code=1
    fi
done

exit $exit_code
