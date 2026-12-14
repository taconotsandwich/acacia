# Capability probes: probe=<kind> on a step runs probe::<kind> first, which
# exits 0 when the capability is ready here and 77 when it is unavailable.
# Cargo is not quiet: the runner reads its status lines in the step's log to
# leave a wait for cargo's file lock out of the step's timeout, and skips them
# when it takes what the probe printed last. A host meant to decode AV1 in
# hardware sets ACACIA_REQUIRE_AV1_DECODE=1, and there the AV1 decoder probes
# fail rather than leave their optional steps unavailable.

set working-directory := "../.."

import "environment.just"

# Ready when the hardware GPU adapter opens.
[group("gpu")]
[env("ACACIA_GPU_TEST_ADAPTER", "hardware")]
gpu-adapter-hardware:
    @cargo run -p acacia-dev-probe --locked -- gpu-adapter

# Ready when the software GPU adapter opens.
[group("gpu")]
[env("ACACIA_GPU_TEST_ADAPTER", "software")]
gpu-adapter-software:
    @cargo run -p acacia-dev-probe --locked -- gpu-adapter

# Ready when a GPU adapter of either class opens, hardware first.
[group("gpu")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
gpu-adapter-any:
    @cargo run -p acacia-dev-probe --locked -- gpu-adapter

# Ready when a GPU adapter supports bindless textures.
[group("gpu")]
[env("ACACIA_GPU_TEST_ADAPTER", "any")]
gpu-bindless-textures:
    @cargo run -p acacia-dev-probe --locked -- gpu-bindless-textures

# Ready when the Vulkan AV1 decoder accepts the hardware GPU adapter.
[group("gpu")]
[env("ACACIA_GPU_TEST_ADAPTER", "hardware")]
vulkan-av1-decoder:
    @cargo run -p acacia-dev-probe --locked -- vulkan-av1-decoder

# Ready when VideoToolbox reports a hardware AV1 decoder.
[group("gpu")]
apple-hardware-av1-decoder:
    @cargo run -p acacia-dev-probe --locked -- apple-hardware-av1-decoder

# Ready when the default audio output device opens.
[group("capabilities")]
audio-output-device:
    @cargo run -p acacia-dev-probe --locked -- audio-output-device

# Ready when Linux network isolation works on this host.
[group("capabilities")]
linux-network-isolation:
    @cargo run -p acacia-dev-probe --locked -- linux-network-isolation

# Ready on a host the packed player supports.
[group("capabilities")]
packed-player-host:
    @cargo run -p acacia-dev-probe --locked -- packed-player-host

# Ready when ACACIA_ACCEPTANCE_ANDROID_DEVICE_ID names a device.
[group("capabilities")]
android-device:
    @cargo run -p acacia-dev-probe --locked -- android-device

# Ready when ACACIA_ACCEPTANCE_IOS_DEVICE_ID names a device.
[group("capabilities")]
ios-device:
    @cargo run -p acacia-dev-probe --locked -- ios-device

# Ready when ACACIA_ACCEPTANCE_WINDOWS_DEVICE_ID names a device.
[group("capabilities")]
windows-device:
    @cargo run -p acacia-dev-probe --locked -- windows-device

# Ready inside a KDE Plasma session on Linux.
[group("capabilities")]
linux-kde-gui:
    @cargo run -p acacia-dev-probe --locked -- linux-kde-gui

# Ready inside a macOS GUI session.
[group("capabilities")]
macos-gui:
    @cargo run -p acacia-dev-probe --locked -- macos-gui

# Ready when ACACIA_CHROME_FOR_TESTING_PATH names the pinned Chrome for Testing.
[group("capabilities")]
chrome-for-testing:
    @cargo run -p acacia-dev-probe --locked -- chrome-for-testing

# Ready when qemu-system-aarch64 is on PATH.
[group("capabilities")]
qemu:
    @cargo run -p acacia-dev-probe --locked -- qemu

# Ready when a Docker or Podman engine answers `info`.
[group("capabilities")]
oci-engine:
    @cargo run -p acacia-dev-probe --locked -- oci-engine

# Ready when kind is on PATH.
[group("capabilities")]
kind:
    @cargo run -p acacia-dev-probe --locked -- kind

# Ready when kubectl is on PATH.
[group("capabilities")]
kubectl:
    @cargo run -p acacia-dev-probe --locked -- kubectl
