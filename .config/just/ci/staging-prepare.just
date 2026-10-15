# Publish one complete manifest set. An interrupted preparation can always be
# repeated from frozen templates, without mixing template revisions.
[private]
_stage-prepare stage:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config; name_check "$1"
    name=$1; directory=$CI_STATE/stages/$name
    exec 8>"$directory/.prepare.lock"
    flock -w 60 8
    stage=$(cat "$directory/stage.json")
    owned "$(jq -r .owner <<<"$stage")"
    [[ $(digest "$directory/published.json") == "$(jq -r .receipt_sha256 <<<"$stage")" ]] || die "staging receipt changed"
    for file in deployment service; do
        [[ $(digest "$directory/input/$file.yaml") == "$(jq -r --arg file "$file" '.templates[$file]' <<<"$stage")" ]] || die "frozen staging template changed: $file"
    done
    if [[ -f $directory/prepared.json && -f $directory/manifests.json ]] &&
        jq -e -s --arg hash "$(digest "$directory/manifests.json")" 'length==1 and (.[0]|.schema==1 and .sha256==$hash)' "$directory/prepared.json" >/dev/null; then exit 0; fi
    deployment=$(kube create --dry-run=client --validate=false -f "$directory/input/deployment.yaml" -o json)
    deployment=$(jq -e --arg name "$name" --arg owner "$CI_OWNER" --arg image "$(jq -r .image.reference <<<"$stage")" '
      if .kind!="Deployment" or (.spec.template.spec.containers|length)!=1 then error("invalid Deployment template") else . end |
      .metadata.namespace=$name | .metadata.labels["acacia.ci.owner"]=$owner | .spec.strategy={type:"Recreate"} |
      .spec.template.spec.containers[0].image=$image | .spec.template.spec.containers[0].imagePullPolicy="IfNotPresent"' <<<"$deployment")
    service=$(kube create --dry-run=client --validate=false -f "$directory/input/service.yaml" -o json)
    service=$(jq -e --arg name "$name" --arg owner "$CI_OWNER" '
      if .kind!="Service" or (.spec.ports|type)!="array" then error("invalid Service template") else . end |
      .metadata.namespace=$name | .metadata.labels["acacia.ci.owner"]=$owner | .spec.type="ClusterIP" | .spec.ports |= map(del(.nodePort))' <<<"$service")
    atomic "$directory/manifests.json" jq -n --argjson deployment "$deployment" --argjson service "$service" '{apiVersion:"v1",kind:"List",items:[$deployment,$service]}'
    atomic "$directory/prepared.json" jq -n --arg hash "$(digest "$directory/manifests.json")" '{schema:1,sha256:$hash}'
