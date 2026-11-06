[private]
_test-catalog:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    just --justfile "$CI_RECIPES/../../../justfile" --dump --dump-format json | jq -e '
      def recipes: .recipes[]?, (.modules[]? | recipes);
      def list($key): .metadata[$key] // "" | split(",") - [""];
      def in_tier($tier): .groups | index($tier);
      [recipes | {groups:[.attributes[]? | objects | .group? // empty],
        metadata:([.attributes[]? | objects | .metadata[]? | split("=") | {(.[0]):.[1]}] | add // {})}] as $steps |
      all($steps[] | select(.metadata.id and (in_tier("fast") or in_tier("dev-only-host")));
        list("host") - ["any","per-host","dev-only-host"] == []) and
      all($steps[] | select(.metadata.id and in_tier("any")); list("host") == ["any"] and .metadata.optional != "true") and
      all($steps[] | select(.metadata.id and list("host") == ["any"] and (list("probe") | index("qemu") | not)); in_tier("any")) and
      all($steps[] | select(in_tier("dev-only-host")); list("host") | index("dev-only-host")) and
      all($steps[] | select(in_tier("android")); list("host") - ["android","dev-only-host"] == []) and
      all($steps[] | select(.metadata.id and in_tier("windows")); list("host") == ["windows"]) and
      all($steps[] | select(.metadata.id and in_tier("ios")); list("host") == ["ios"]) and
      all($steps[] | select(.metadata.id and in_tier("macos")); list("host") - ["macos","macos-aarch64"] == []) and
      all($steps[] | select(list("host") | any(IN("macos","macos-aarch64"))); in_tier("macos")) and
      all($steps[] | select(.metadata.id and in_tier("linux")); list("host") - ["linux","linux-aarch64","linux-x86_64"] == []) and
      all($steps[] | select(list("host") | any(IN("linux","linux-aarch64","linux-x86_64"))); in_tier("linux")) and
      all($steps[] | select(.metadata.id and in_tier("host")); list("host") == ["per-host"]) and
      all($steps[] | select(list("host") | index("per-host")); in_tier("host")) and
      all($steps[] | select(in_tier("qemu")); list("probe") | index("qemu")) and
      any($steps[]; .metadata.id == "linux.local-ci-tests" and .groups == ["linux"] and .metadata.optional != "true")' >/dev/null
