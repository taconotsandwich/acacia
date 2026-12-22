[private]
_test-catalog:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    just --justfile "$CI_RECIPES/../../../justfile" --dump --dump-format json | jq -e '
      def recipes: .recipes[]?, (.modules[]? | recipes);
      def list($key): .metadata[$key] // "" | split(",") - [""];
      def host_tier: if . == "per-host" then "host" elif startswith("linux") then "linux"
        elif startswith("macos") then "macos" elif startswith("android") then "android" else . end;
      def in_tier($tier): .groups | index($tier);
      [recipes | {groups:[.attributes[]? | objects | .group? // empty],
        metadata:([.attributes[]? | objects | .metadata[]? | split("=") | {(.[0]):.[1]}] | add // {})} | if .metadata.id then .groups = ((.groups + [.metadata.host | host_tier]) | unique) else . end] as $steps |
      all($steps[] | select(.metadata.id and in_tier("fast")); list("host") - ["any","any-dev-only-host","per-host","dev-only-host"] == []) and
      all($steps[] | select(.metadata.id and in_tier("any")); list("host") == ["any"] and .metadata.optional != "true") and
      all($steps[] | select(list("host") == ["any"]); in_tier("any")) and
      all($steps[] | select(.metadata.id and in_tier("any-dev-only-host")); list("host") == ["any-dev-only-host"] and .metadata.optional != "true") and
      all($steps[] | select(list("host") | index("any-dev-only-host")); in_tier("any-dev-only-host")) and
      all($steps[] | select(.metadata.id and in_tier("dev-only-host")); list("host") == ["dev-only-host"]) and
      all($steps[] | select(list("host") | index("dev-only-host")); in_tier("dev-only-host")) and
      all($steps[] | select(.metadata.id and in_tier("web")); list("host") == ["web"]) and
      all($steps[] | select(list("host") | index("web")); in_tier("web")) and
      all($steps[] | select(.metadata.id and in_tier("no-std")); list("host") == ["no-std"]) and
      all($steps[] | select(list("host") | index("no-std")); in_tier("no-std")) and
      all($steps[] | select(list("probe") | index("qemu")); in_tier("linux")) and
      all($steps[] | select(.metadata.id and in_tier("net")); list("host") == ["net"]) and
      all($steps[] | select(list("host") | index("net")); in_tier("net")) and
      ([$steps[] | select(.metadata.id and in_tier("android")) | .metadata.id] | sort) ==
        ["android.cli-export","android.cli-export-device","isolation.audio-io-android-lint","isolation.runtime-android-lint"] and
      all($steps[] | select(in_tier("android")); list("host") - ["android","android-ndk"] == []) and
      all($steps[] | select(.metadata.id and in_tier("windows")); list("host") == ["windows"]) and
      all($steps[] | select(.metadata.id and in_tier("ios")); list("host") == ["ios"]) and
      all($steps[] | select(.metadata.id and in_tier("macos")); list("host") - ["macos","macos-aarch64"] == []) and
      all($steps[] | select(list("host") | any(IN("macos","macos-aarch64"))); in_tier("macos")) and
      all($steps[] | select(.metadata.id and in_tier("ui")); list("host") == ["ui"]) and
      all($steps[] | select(list("host") | index("ui")); in_tier("ui")) and
      all($steps[] | select(.metadata.id and in_tier("linux")); list("host") - ["linux","linux-aarch64","linux-x86_64"] == []) and
      all($steps[] | select(list("host") | any(IN("linux","linux-aarch64","linux-x86_64"))); in_tier("linux")) and
      all($steps[] | select(.metadata.id and in_tier("host")); list("host") == ["per-host"]) and
      all($steps[] | select(list("host") | index("per-host")); in_tier("host")) and
      ([$steps[] | select(.metadata.groups)] | length == 1 and
        all(.[]; (.metadata | keys) == ["groups"] and .groups == [])) and
      any($steps[]; .metadata.id == "linux.local-ci-tests" and .groups == ["linux"] and .metadata.optional != "true")' >/dev/null
