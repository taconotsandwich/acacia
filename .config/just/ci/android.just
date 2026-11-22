# Each Android pod gets a KVM allocation for its device container alone.
[private]
_kvm-plugin:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config
    device=$(jq -cn --argjson count "$CI_WORKERS" '{name:"kvm",groups:[{count:$count,paths:[{path:"/dev/kvm",permissions:"rw"}]}]}')
    ci _device-plugin kvm "$device" '[{"name":"kvm","path":"/dev/kvm","type":"CharDevice"}]'

[private]
_kvm-setup:
    #!/usr/bin/env bash
    source "$ACACIA_CI_RECIPES/common.sh"
    config
    if jq -e '.kvm == true' <<<"$CI_CONFIG" >/dev/null; then
        ci _kvm-plugin | kube apply -f - >&2
        ACACIA_CI_HOST_TIMEOUT=180 kube rollout status daemonset/acacia-kvm-plugin -n kube-system --timeout=150s >&2
        ACACIA_CI_HOST_TIMEOUT=90 kube wait node/"$CI_CLUSTER-control-plane" --for="jsonpath={.status.allocatable.acacia\\.ci/kvm}=$CI_WORKERS" --timeout=60s >&2
    else
        kube delete daemonset acacia-kvm-plugin -n kube-system --ignore-not-found >&2
        printf 'acacia-ci: no KVM device; Android emulation is unavailable\n' >&2
    fi

# Use the same boot-completed check and deadline as containers/android/run.
[private]
_android-wait:
    #!/usr/bin/env bash
    set -euo pipefail
    start=$SECONDS
    while ((SECONDS - start < 600)); do
        value=$(timeout --kill-after=1 10 adb -s "${ACACIA_ACCEPTANCE_ANDROID_DEVICE_ID:?}" shell getprop sys.boot_completed 2>/dev/null || true)
        if [[ ${value%$'\r'} == 1 ]]; then
            printf 'Android device booted in %s s\n' "$((SECONDS - start))"
            exit 0
        fi
        sleep 2
    done
    printf 'Android device did not boot within 600 s\n' >&2
    exit 1
