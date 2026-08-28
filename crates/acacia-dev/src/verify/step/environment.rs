use super::{HostPlatform, Step, StepKind, UiPlatform};

impl Step {
    pub(crate) fn required_environment(&self) -> &'static str {
        match self.kind {
            StepKind::Command => "headless",
            StepKind::HostRequired(HostPlatform::LinuxX86_64) => "linux-x86_64",
            StepKind::HostRequired(HostPlatform::MacOsAarch64) => "macos-aarch64",
            StepKind::HostRequired(HostPlatform::WindowsX86_64) => "windows-x86_64",
            StepKind::HostRequired(HostPlatform::UnixDesktop) => "unix-desktop",
            StepKind::UiSessionRequired(UiPlatform::LinuxKde) => "linux-kde-gui",
            StepKind::UiSessionRequired(UiPlatform::MacOs) => "macos-gui",
        }
    }
}
