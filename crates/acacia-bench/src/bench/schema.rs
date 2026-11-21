use super::metrics::Metric;
use serde::Deserialize;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Runner {
    CargoCriterion,
    CargoInstructions,
    CargoCallgrind,
    CargoCounter,
    CargoExample,
    DotnetCallgrind,
    DotnetExample,
    CiBackends,
    BundleSize,
    Command,
}

impl Runner {
    pub(super) fn instructions(self) -> bool {
        matches!(
            self,
            Self::CargoInstructions | Self::CargoCallgrind | Self::DotnetCallgrind
        )
    }
    pub(super) fn supports(self, metric: Metric) -> bool {
        match self {
            Self::CargoInstructions | Self::CargoCallgrind | Self::DotnetCallgrind => {
                metric == Metric::Instructions
            }
            Self::Command => true,
            Self::CiBackends | Self::DotnetExample => metric == Metric::Nanoseconds,
            Self::CargoCriterion => matches!(
                metric,
                Metric::GpuNanoseconds | Metric::Count | Metric::Bytes
            ),
            Self::CargoCounter | Self::BundleSize => {
                matches!(metric, Metric::Bytes | Metric::Count)
            }
            _ => metric != Metric::Instructions,
        }
    }
}
impl std::fmt::Display for Runner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::CargoCriterion => "cargo-criterion",
            Self::CargoInstructions => "cargo-instructions",
            Self::CargoCallgrind => "cargo-callgrind",
            Self::CargoCounter => "cargo-counter",
            Self::CargoExample => "cargo-example",
            Self::DotnetCallgrind => "dotnet-callgrind",
            Self::DotnetExample => "dotnet-example",
            Self::CiBackends => "ci-backends",
            Self::BundleSize => "bundle-size",
            Self::Command => "command",
        })
    }
}
pub(super) const CAPABILITIES: &[&str] = &[
    "gpu",
    "audio-output-device",
    "chrome-for-testing",
    "macos",
    "process-metrics",
    "linux-network-isolation",
    "ci-workers",
    "ios-simulator",
    "android-emulator",
    "engine-build-source",
    "unix",
    "linux",
    "windows",
    "pulseaudio-fixture",
    "pipewire-fixture",
];
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Fixture {
    WasmBindgen,
    ImportWorker,
    PlayChild,
}
impl Fixture {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::WasmBindgen => "wasm-bindgen",
            Self::ImportWorker => "import-worker",
            Self::PlayChild => "play-child",
        }
    }
}
impl std::fmt::Display for Fixture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}
