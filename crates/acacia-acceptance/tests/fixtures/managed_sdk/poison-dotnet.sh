#!/bin/sh
set -eu
if [ -n "${ACACIA_ACCEPTANCE_DOTNET_POISON_LOG-}" ]; then
    printf 'poison\n' >> "${ACACIA_ACCEPTANCE_DOTNET_POISON_LOG}"
fi
printf 'acacia-managed-sdk-fixture: poison dotnet was invoked\n' >&2
exit 87
