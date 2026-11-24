# CI cluster reference

## State and settings

- The CI keeps its state in `$ACACIA_CI_STATE`, by default
  `~/.local/state/acacia-ci/`. Each machine has its own.
- `config.json` there holds the machine's settings: worker count, CPUs,
  memory and disk per worker, GPU shares, cluster name and registry port.
  `just ci up` writes it on the first start. Later starts reuse it, and
  their sizing options (`--workers`, `--cpus`, `--memory-mib`,
  `--disk-mib`, `--gpu-shares`) change it.
- `worker-image.json` names the published worker, KDE and Android images
  by digest. A submission fails until `just ci image` has published them.
- `reconcile.log` holds the output of the reconcilers that `wait` and
  `drain` start.

## Runs

`runs/<id>/` holds one submission:

| Path | Holds |
|---|---|
| `input/spec.json` | The submission: tiers, filters, command, resources, deadline |
| `input/source.tar` | The snapshot the workers mount read-only; runs of one submission share it |
| `queued.json`, `submitted.json`, `launch.json` | Lifecycle marks |
| `retained.json` | The final outcome once evidence is retained |
| `cleaned.json` | Execution objects removed |
| `results/<attempt>/result.json` | Outcome, peak memory, sampled disk, CPU accounting, image |
| `results/<attempt>/workload-<n>.log` | The workload's output for iteration `n` |
| `results/<attempt>/steps-<n>/<step id>.log` | Each step's log for iteration `n` |
| `results/<attempt>/sccache*.json` | Compile cache statistics |
| `results/controller/` | Kubernetes-side logs and events |

An outcome of `infrastructure-failed` with "verification plan contains no
steps" means the filters selected nothing in that tier. That's a submission
mistake, not a red.

## Images

Workers run images published to the cluster's registry by digest:

1. Build the local image from `containers/fedora/Containerfile`.
2. Publish it with `just ci image <local image id>`. That pushes the
   worker image and builds the KDE and Android device images from it.

A queued run pulls its image only at launch, so the registry keeps every
image an unfinished run names.

## Shared compile cache

`just ci cache-env` prints the settings that point `containers/fedora/run`
at the CI's compile cache. `eval` them before a container build, and local
builds and CI workers reuse each other's compiled crates.
