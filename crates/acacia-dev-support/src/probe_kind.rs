#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProbeKind {
    GpuAdapter,
    GpuBindlessTextures,
    VulkanAv1Decoder,
    AppleHardwareAv1Decoder,
    AudioOutputDevice,
    LinuxNetworkIsolation,
    PackedPlayerHost,
    AndroidDevice,
    IosDevice,
    WindowsDevice,
    LinuxKdeGui,
    MacOsGui,
    ChromeForTesting,
    Qemu,
    OciEngine,
    Kind,
    Kubectl,
}

impl ProbeKind {
    pub const ALL: [Self; 17] = [
        Self::GpuAdapter,
        Self::GpuBindlessTextures,
        Self::VulkanAv1Decoder,
        Self::AppleHardwareAv1Decoder,
        Self::AudioOutputDevice,
        Self::LinuxNetworkIsolation,
        Self::PackedPlayerHost,
        Self::AndroidDevice,
        Self::IosDevice,
        Self::WindowsDevice,
        Self::LinuxKdeGui,
        Self::MacOsGui,
        Self::ChromeForTesting,
        Self::Qemu,
        Self::OciEngine,
        Self::Kind,
        Self::Kubectl,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::GpuAdapter => "gpu-adapter",
            Self::GpuBindlessTextures => "gpu-bindless-textures",
            Self::VulkanAv1Decoder => "vulkan-av1-decoder",
            Self::AppleHardwareAv1Decoder => "apple-hardware-av1-decoder",
            Self::AudioOutputDevice => "audio-output-device",
            Self::LinuxNetworkIsolation => "linux-network-isolation",
            Self::PackedPlayerHost => "packed-player-host",
            Self::AndroidDevice => "android-device",
            Self::IosDevice => "ios-device",
            Self::WindowsDevice => "windows-device",
            Self::LinuxKdeGui => "linux-kde-gui",
            Self::MacOsGui => "macos-gui",
            Self::ChromeForTesting => "chrome-for-testing",
            Self::Qemu => "qemu",
            Self::OciEngine => "oci-engine",
            Self::Kind => "kind",
            Self::Kubectl => "kubectl",
        }
    }
}
