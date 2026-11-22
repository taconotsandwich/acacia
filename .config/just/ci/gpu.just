# Render the kind mounts before creating the node. Device mounts cannot be added later.
[private]
_kind-config:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config
    jq '{kind:"Cluster", apiVersion:"kind.x-k8s.io/v1alpha4", nodes:[{role:"control-plane", image:.node_image,
        extraMounts:([{hostPath:.state, containerPath:"/acacia-ci"}] +
          (if (.gpu_render_nodes | length) > 0 then [{hostPath:"/dev/dri",containerPath:"/dev/dri"}] else [] end) +
          (if .gpu_udmabuf then [{hostPath:"/dev/udmabuf",containerPath:"/dev/udmabuf"}] else [] end) +
          (if .kvm then [{hostPath:"/dev/kvm",containerPath:"/dev/kvm"}] else [] end))}]}' <<<"$CI_CONFIG"

# One share includes every render node and, when available, udmabuf. KWin
# 6.8 uses udmabuf for llvmpipe when it cannot use a hardware render device.
# The plugin only discovers devices and serves kubelet RPCs; the runtime grants device access.
[private]
_gpu-plugin:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config
    device=$(jq -cn --argjson c "$CI_CONFIG" '{name:"gpu",groups:[{count:$c.gpu_shares,paths:(($c.gpu_render_nodes + (if $c.gpu_udmabuf then ["/dev/udmabuf"] else [] end)) | map({path:.,permissions:"rw"}))}]}')
    paths=$(jq -cn --argjson c "$CI_CONFIG" '(if ($c.gpu_render_nodes|length) > 0 then [{name:"dri",path:"/dev/dri",type:"Directory"}] else [] end) +
        (if $c.gpu_udmabuf then [{name:"udmabuf",path:"/dev/udmabuf",type:"CharDevice"}] else [] end)')
    ci _device-plugin gpu "$device" "$paths"

# Render the shared device-plugin deployment; only allocated resources reach workers.
[private]
_device-plugin name device paths:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    jq -n --arg image "$CI_DEVICE_PLUGIN_IMAGE" --arg name "acacia-$1-plugin" --argjson device "$2" --argjson paths "$3" '
      {"app.kubernetes.io/name":$name} as $labels |
      {apiVersion:"apps/v1",kind:"DaemonSet",metadata:{name:$name,namespace:"kube-system"},
       spec:{selector:{matchLabels:$labels},template:{metadata:{labels:$labels},spec:{
        automountServiceAccountToken:false,nodeSelector:{"kubernetes.io/os":"linux"},
        tolerations:[{operator:"Exists",effect:"NoSchedule"},{operator:"Exists",effect:"NoExecute"}],
        containers:[{name:"plugin",image:$image,args:["--domain","acacia.ci","--device",($device|tojson)],
          resources:{requests:{cpu:"50m",memory:"16Mi"},limits:{cpu:"100m",memory:"64Mi"}},
          securityContext:{readOnlyRootFilesystem:true,allowPrivilegeEscalation:false,
            capabilities:{drop:["ALL"]},seccompProfile:{type:"RuntimeDefault"}},
          volumeMounts:([{name:"plugins",mountPath:"/var/lib/kubelet/device-plugins"}] +
            ($paths|map({name:.name,mountPath:.path,readOnly:true})))}],
        volumes:([{name:"plugins",hostPath:{path:"/var/lib/kubelet/device-plugins",type:"Directory"}}] +
          ($paths|map({name:.name,hostPath:{path:.path,type:.type}})))}}}}'

[private]
_gpu-setup:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config
    if jq -e '(.gpu_render_nodes | length > 0) or .gpu_udmabuf == true' <<<"$CI_CONFIG" >/dev/null; then
        ci _gpu-plugin | kube apply -f - >&2
        ACACIA_CI_HOST_TIMEOUT=180 kube rollout status daemonset/acacia-gpu-plugin -n kube-system --timeout=150s >&2
        ACACIA_CI_HOST_TIMEOUT=90 kube wait node/"$CI_CLUSTER-control-plane" --for="jsonpath={.status.allocatable.acacia\\.ci/gpu}=$(jq -r .gpu_shares <<<"$CI_CONFIG")" --timeout=60s >&2
    else
        kube delete daemonset acacia-gpu-plugin -n kube-system --ignore-not-found >&2
        printf 'acacia-ci: no DRM render nodes or udmabuf; KDE compositing is unavailable\n' >&2
    fi
