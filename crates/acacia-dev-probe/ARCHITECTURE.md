# acacia-dev-probe

The capability probe binary: it tells the step runner whether this host
can run a step that needs a GPU, a device, a GUI session or an external
tool, and holds the macOS native UI tests.

Package: none. Zone: dev.

## Responsibilities

- Answers one `ProbeKind` per run with an exit status: ready, failed,
  usage error, or unavailable.
- Tells unavailable (the host lacks the capability, so the step is
  skipped) apart from failed (the capability is set up but broken).
- Starts no engine: the GPU probes talk to Vulkan or Metal directly, the
  audio probe opens a raw `cpal` stream that writes silence.

## Layout

| Module | Responsibility |
|---|---|
| `src/main.rs` | Drops the `cargo run` environment and calls `probe::probe` |
| `probe` | Argument parsing, the `ProbePreflight` impl for every `ProbeKind`, exit statuses, network isolation, target devices, tools, OCI engines, Chrome for Testing |
| `probe::gpu` (`src/probe_gpu.rs`) | `HostGpu`, `Failure`, the adapter line, the bindless-textures threshold |
| `src/probe_vulkan.rs`, `src/probe_metal.rs` | The per-platform `platform::probe`: Vulkan through `ash` and `acacia-vulkan-host` (with AV1 decode support) on Linux and Windows, Metal on macOS |
| `probe::audio` (`src/probe_audio.rs`) | Waits for one default-output callback |
| `ui_session` | KDE and macOS GUI session checks from environment variables |
| `src/tests/` | Probe classification tests and the ignored macOS UI tests |

## Key types

- `ProbeKind` (from `acacia-dev-support`): the capabilities; its `name`
  is the command-line argument and the `probe::<kind>` recipe name.
- `CapabilityPreflight`: `Ready`, `Unavailable` or `Failed`, mapped to
  `READY_STATUS`, `UNAVAILABLE_STATUS` (77) and `FAILED_STATUS`;
  `USAGE_STATUS` answers a bad argument.
- `HostGpu`: the chosen adapter's name, class, backend, bindless support
  and sampled-image array size, and on Vulkan hosts its AV1 decode result.

## Flow

1. A verify step with `probe=<kind>` metadata makes the step runner run
   the `probe::<kind>` recipe in `.config/just/probe.just`, which runs
   this binary with the kind's name.
2. `probe_with` finds the `ProbeKind`, `ProbePreflight::preflight` reads
   the environment (`ACACIA_GPU_TEST_ADAPTER`,
   `ACACIA_REQUIRE_AV1_DECODE`, the device id variables) and checks the
   host.
3. The result becomes the exit status, with the reason on stderr.

## Invariants and decisions

1. A missing tool, device id, session or adapter is unavailable; a tool
   that is present but does not run, an empty device id or a
   misconfigured Chrome for Testing is failed. A broken setup never
   reads as a skipped step.
2. `ACACIA_REQUIRE_AV1_DECODE=1` turns an unavailable AV1 decoder into a
   failure, for hosts meant to decode AV1 in hardware.
3. GPU and network isolation results are computed once per process
   (`OnceLock`), the GPU result once per adapter policy.
4. `gpu-bindless-textures` needs 64 sampled-image array elements per
   stage; Metal reports that only on argument buffers tier 2.

## Dependencies

- `acacia-dev-support` (`ProbeKind`, host triple, cargo environment),
  `acacia-chrome-for-testing` (browser lookup), `cpal`;
  `acacia-vulkan-host` and `ash` on Linux and Windows, `objc2-metal` on
  macOS. Tests add `acacia-paths` and, on macOS, `acacia-project`.
- Dependents: none; the step runner reaches it through the `probe`
  recipes.

## Testing

- `src/tests/probe/` covers argument handling and every classification;
  `src/tests/session_probes.rs` the session checks.
- The macOS UI tests are ignored by default and need a logged-in GUI
  session: `mac_ui_preflight` checks the helpers, and
  `mac_ui_native_editor_smoke` and `mac_ui_native_plugin_editor` launch
  the staged macOS editor app bundle and drive it through System Events
  and its control socket.
- Steps: `fast.dev-tests`, `ui-mac.preflight`,
  `ui-mac.native-editor-smoke`, `ui-mac.native-plugin-editor` (the last
  three run those tests by exact name). The crate is in
  `NAMED_STEP_PACKAGES`, so it has no breadth step.

## Entry points

- The `acacia-dev-probe` binary, one `ProbeKind` name per run, through
  the recipes in `.config/just/probe.just`.
