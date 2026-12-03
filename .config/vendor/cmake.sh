#!/bin/sh
set -eu
PATH=/usr/bin:/bin:/usr/sbin:/sbin
export PATH

# Print the CMake executable recipes use. macOS and Linux x86_64 and aarch64
# bootstrap the pinned release into local/; CI units and other hosts use the
# image's or host's cmake.
[ "${ACACIA_CHECK_UNIT-}" != 1 ] || { printf '%s\n' cmake; exit 0; }
case "$(uname -s)/$(uname -m)" in
Darwin/*) platform=macos-universal executable=CMake.app/Contents/bin/cmake ;;
Linux/x86_64) platform=linux-x86_64 executable=bin/cmake ;;
Linux/aarch64) platform=linux-aarch64 executable=bin/cmake ;;
*) printf '%s\n' cmake; exit 0 ;;
esac

root=$1
check=${2-}
case "$check" in '' | --check) ;; *) exit 2 ;; esac
pins=$root/.config/dev-tools.toml
version=$(sed -n 's/^cmake = "\([^"]*\)"$/\1/p' "$pins")
hash=$(sed -n 's/^cmake-'"$platform"'-sha256 = "\([^"]*\)"$/\1/p' "$pins")
case "$version" in 4.*) ;; *) printf '%s\n' 'Pin a stable CMake 4.x release' >&2; exit 1 ;; esac
case "$version" in *[!0-9.]*) exit 1 ;; esac
case "$hash" in '' | *[!0-9a-f]*) exit 1 ;; esac
[ "${#hash}" -eq 64 ] || exit 1

if [ -n "${ACACIA_LOCAL_ROOT-}" ]; then
    base=$ACACIA_LOCAL_ROOT
else
    common=$(git -C "$root" rev-parse --path-format=absolute --git-common-dir)
    base=${common%/*}/local
fi
destination=$base/cmake/$version
receipt=$(printf 'cmake %s\n%s\nSHA256=%s\n' "$version" "$platform" "$hash")
if [ -f "$destination/.acacia-local" ]; then
    existing=$(cat "$destination/.acacia-local")
    if [ "$existing" = "$receipt" ] && "$destination/$executable" --version >/dev/null 2>&1; then
        printf '%s\n' "$destination/$executable"
        exit 0
    fi
elif [ -e "$destination" ] || [ -L "$destination" ]; then
    printf 'Refusing to replace unmanaged tool directory: %s\n' "$destination" >&2
    exit 1
fi
if [ "$check" = --check ]; then
    printf 'cmake %s: missing or stale in %s; run `just vendor tools`\n' "$version" "$base" >&2
    exit 1
fi

mkdir -p "$base/cmake"
lock=$base/cmake/.bootstrap-lock
if ! mkdir "$lock" 2>/dev/null; then
    printf 'CMake bootstrap is already running: %s\n' "$lock" >&2
    exit 1
fi
scratch=$base/cmake/.staging-$$
trap 'rm -rf "$scratch"; rmdir "$lock"' EXIT
trap 'exit 1' HUP INT TERM
mkdir "$scratch"
archive=cmake-$version-$platform.tar.gz
url=https://github.com/Kitware/CMake/releases/download/v$version/$archive
printf 'Fetch cmake %s from %s\n' "$version" "$url" >&2
curl -fL "$url" -o "$scratch/$archive"
case "$platform" in
macos-*) actual=$(shasum -a 256 "$scratch/$archive") ;;
*) actual=$(sha256sum "$scratch/$archive") ;;
esac
actual=${actual%% *}
if [ "$actual" != "$hash" ]; then
    printf 'cmake %s: archive has SHA256 %s, pinned %s\n' "$version" "$actual" "$hash" >&2
    exit 1
fi
printf 'cmake %s: SHA256=%s\n' "$version" "$actual" >&2
tar -xzf "$scratch/$archive" -C "$scratch"
prepared=$scratch/cmake-$version-$platform
"$prepared/$executable" --version >&2
printf '%s\n' "$receipt" > "$prepared/.acacia-local"
if [ -e "$destination" ]; then
    [ -f "$destination/.acacia-local" ] || exit 1
    rm -rf "$destination"
fi
mv "$prepared" "$destination"
printf '%s\n' "$destination/$executable"
