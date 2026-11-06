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
      [ {tiers:["fast"], gates:["any","dev-support-environment","linux","linux-x86_64"]},
        {tiers:["general","dev-support-environment","linux"], gates:["any","dev-support-environment","linux","linux-x86_64"]},
        {tiers:["fast"], gates:["any","dev-support-environment","macos","macos-aarch64"]},
        {tiers:["general","dev-support-environment","mac"], gates:["any","dev-support-environment","macos","macos-aarch64"]} ] |
      all(.[]; . as $host | all($steps[];
        if .metadata.id and .metadata.optional != "true" and any(.groups[]; . as $tier | $host.tiers | index($tier))
        then (list("host") - $host.gates | length) == 0 else true end)) and
      all($steps[] | select(in_tier("general")); list("host") == ["any"] and .metadata.optional != "true" and .metadata.rows == null) and
      all($steps[] | select(in_tier("dev-support-environment")); list("host") | index("dev-support-environment")) and
      all($steps[] | select(in_tier("android")); list("probe") | index("android-device")) and
      all($steps[] | select(in_tier("qemu")); list("probe") | index("qemu")) and
      all($steps[] | select(.metadata.id and in_tier("mac")); list("host") | length > 0 and (. - ["macos","macos-aarch64"] | length) == 0) and
      all($steps[] | select(.metadata.id and in_tier("linux")); list("host") | length > 0 and (. - ["linux","linux-x86_64"] | length) == 0) and
      any($steps[]; .metadata.id == "linux.local-ci-tests" and .groups == ["linux"] and .metadata.optional != "true")' >/dev/null
