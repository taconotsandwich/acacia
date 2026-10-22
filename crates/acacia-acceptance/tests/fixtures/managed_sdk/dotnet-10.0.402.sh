#!/bin/sh
set -eu
if [ -n "${ACACIA_ACCEPTANCE_DOTNET_LOG-}" ]; then
    printf '%s\t%s\t%s\n' "$0" "${DOTNET_ROOT-}" "$*" >> "${ACACIA_ACCEPTANCE_DOTNET_LOG}"
fi
if [ "${1-}" = "--version" ]; then
    printf '10.0.402\n'
    exit 0
fi
printf 'acacia-managed-sdk-fixture: captured %s\n' "$*" >&2
exit 86
