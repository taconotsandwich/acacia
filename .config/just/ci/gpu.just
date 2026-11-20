# Render the kind mounts before creating the node. Device mounts cannot be added later.
[private]
_kind-config:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config
    jq '{kind:"Cluster", apiVersion:"kind.x-k8s.io/v1alpha4", nodes:[{role:"control-plane", image:.node_image,
        extraMounts:([{hostPath:.state, containerPath:"/acacia-ci"}] +
          (if (.gpu_render_nodes | length) > 0 then [{hostPath:"/dev/dri",containerPath:"/dev/dri"}] else [] end))}]}' <<<"$CI_CONFIG"

# One resource share includes every render node, preserving the engine's adapter selection.
# The plugin only discovers devices and serves kubelet RPCs; the runtime grants device access.
[private]
_gpu-plugin:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config
    jq -n --arg image "$CI_GPU_PLUGIN_IMAGE" --argjson c "$CI_CONFIG" '
      {name:"gpu",groups:[{count:$c.gpu_shares,paths:($c.gpu_render_nodes | map({path:.,permissions:"rw"}))}]} as $device |
      {"app.kubernetes.io/name":"acacia-gpu-plugin"} as $labels |
      {apiVersion:"apps/v1",kind:"DaemonSet",metadata:{name:"acacia-gpu-plugin",namespace:"kube-system"},
       spec:{selector:{matchLabels:$labels},template:{metadata:{labels:$labels},spec:{
        automountServiceAccountToken:false,nodeSelector:{"kubernetes.io/os":"linux"},
        tolerations:[{operator:"Exists",effect:"NoSchedule"},{operator:"Exists",effect:"NoExecute"}],
        containers:[{name:"plugin",image:$image,args:["--domain","acacia.ci","--device",($device|tojson)],
          resources:{requests:{cpu:"50m",memory:"16Mi"},limits:{cpu:"100m",memory:"64Mi"}},
          securityContext:{readOnlyRootFilesystem:true,allowPrivilegeEscalation:false,
            capabilities:{drop:["ALL"]},seccompProfile:{type:"RuntimeDefault"}},
          volumeMounts:[{name:"plugins",mountPath:"/var/lib/kubelet/device-plugins"},
            {name:"dri",mountPath:"/dev/dri",readOnly:true}]}],
        volumes:[{name:"plugins",hostPath:{path:"/var/lib/kubelet/device-plugins",type:"Directory"}},
          {name:"dri",hostPath:{path:"/dev/dri",type:"Directory"}}]}}}}'

[private]
_gpu-setup:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config
    if jq -e '.gpu_render_nodes | length > 0' <<<"$CI_CONFIG" >/dev/null; then
        ci _gpu-plugin | kube apply -f - >&2
        ACACIA_CI_HOST_TIMEOUT=180 kube rollout status daemonset/acacia-gpu-plugin -n kube-system --timeout=150s >&2
        ACACIA_CI_HOST_TIMEOUT=90 kube wait node/"$CI_CLUSTER-control-plane" --for="jsonpath={.status.allocatable.acacia\\.ci/gpu}=$(jq -r .gpu_shares <<<"$CI_CONFIG")" --timeout=60s >&2
    else
        kube delete daemonset acacia-gpu-plugin -n kube-system --ignore-not-found >&2
        printf 'acacia-ci: no DRM render nodes; workers use software Vulkan (llvmpipe)\n' >&2
    fi
