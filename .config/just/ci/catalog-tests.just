[private]
_test-catalog:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    just --justfile "$CI_RECIPES/../../../justfile" --dump --dump-format json | jq -e '
      def recipes: .recipes[]?, (.modules[]? | recipes);
      [recipes | {groups:[.attributes[]? | objects | .group? // empty],
        metadata:([.attributes[]? | objects | .metadata[]? | split("=") | {(.[0]):.[1]}] | add // {})}] as $steps |
      [ {tiers:["fast"], gates:["unix-desktop","linux","linux-x86_64"]},
        {tiers:["general","linux"], gates:["unix-desktop","linux","linux-x86_64"]},
        {tiers:["fast"], gates:["unix-desktop","macos","macos-aarch64"]},
        {tiers:["general","mac"], gates:["unix-desktop","macos","macos-aarch64"]} ] |
      all(.[]; . as $host | all($steps[];
        if .metadata.id and .metadata.optional != "true" and any(.groups[]; . as $tier | $host.tiers | index($tier))
        then ((.metadata.host // "" | split(",") - [""]) - $host.gates | length) == 0 else true end)) and
      any($steps[]; .metadata.id == "linux.local-ci-tests" and .groups == ["linux"] and .metadata.optional != "true")' >/dev/null
