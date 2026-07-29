use std::{
    collections::BTreeSet,
    fmt,
    path::{Path, PathBuf},
};

use acacia_gpu::{GpuDevice, GpuError};
use acacia_script_cs::hosting::hostfxr::{discover_hostfxr, Hostfxr, HostfxrError};

use super::{
    CapabilityProbeFacts, CapabilityProbeLease, CapabilityProbeRegistry, RunnerCapability,
};
use crate::contract::ScenarioCapability;

const GPU_PROBE_ID: &str = "gpu-device";
const UNIX_EDITOR_HOST_PROBE_ID: &str = "unix-editor-host";
const NATIVE_FFI_PROBE_ID: &str = "native-ffi-main-program";
const NATIVE_FFI_SYMBOL: &str = "acacia_ffi_main_program_marker";
const NATIVE_FFI_SYMBOL_BYTES: &[u8] = b"acacia_ffi_main_program_marker\0";
const DOTNET_PROBE_ID: &str = "dotnet-hostfxr";

type NativeFfiMarker = extern "C" fn() -> u32;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum HostCapabilityProbeCollectionError {
    UnsupportedCapabilities {
        capabilities: Vec<ScenarioCapability>,
    },
    ProbeRegistration {
        capability: ScenarioCapability,
        reason: String,
    },
}

impl fmt::Display for HostCapabilityProbeCollectionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedCapabilities { capabilities } => write!(
                formatter,
                "host capability collector does not implement: {}",
                capabilities
                    .iter()
                    .map(|capability| capability.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Self::ProbeRegistration { capability, reason } => write!(
                formatter,
                "host capability probe `{}` could not be registered: {reason}",
                capability.as_str()
            ),
        }
    }
}

impl std::error::Error for HostCapabilityProbeCollectionError {}

enum ConcreteProbeResult<Owner> {
    Available {
        facts: CapabilityProbeFacts,
        owner: Owner,
    },
    Unavailable {
        reason: String,
    },
    Failed {
        reason: String,
    },
}

pub fn collect_host_capability_probes(
    requirements: &[RunnerCapability],
) -> Result<CapabilityProbeRegistry, HostCapabilityProbeCollectionError> {
    collect_host_capability_probes_with(requirements, probe_supported_host_capability)
}

fn collect_host_capability_probes_with(
    requirements: &[RunnerCapability],
    mut probe: impl FnMut(ScenarioCapability, &mut CapabilityProbeRegistry) -> Result<(), String>,
) -> Result<CapabilityProbeRegistry, HostCapabilityProbeCollectionError> {
    let requested = requirements
        .iter()
        .map(|requirement| requirement.capability)
        .collect::<BTreeSet<_>>();
    let unsupported = requested
        .iter()
        .copied()
        .filter(|capability| !is_supported_host_capability(*capability))
        .collect::<Vec<_>>();
    if !unsupported.is_empty() {
        return Err(
            HostCapabilityProbeCollectionError::UnsupportedCapabilities {
                capabilities: unsupported,
            },
        );
    }

    let mut registry = CapabilityProbeRegistry::default();
    for capability in requested {
        probe(capability, &mut registry).map_err(|reason| {
            HostCapabilityProbeCollectionError::ProbeRegistration { capability, reason }
        })?;
    }
    Ok(registry)
}

const fn is_supported_host_capability(capability: ScenarioCapability) -> bool {
    matches!(
        capability,
        ScenarioCapability::Gpu
            | ScenarioCapability::UnixEditorHost
            | ScenarioCapability::NativeFfi
            | ScenarioCapability::Dotnet
    )
}

fn probe_supported_host_capability(
    capability: ScenarioCapability,
    registry: &mut CapabilityProbeRegistry,
) -> Result<(), String> {
    match capability {
        ScenarioCapability::Gpu => register_gpu_probe(registry, gpu_probe()),
        ScenarioCapability::UnixEditorHost => {
            register_unix_editor_host_probe(registry, unix_editor_host_probe())
        }
        ScenarioCapability::NativeFfi => register_native_ffi_probe(registry, native_ffi_probe()),
        ScenarioCapability::Dotnet => register_dotnet_probe(registry, dotnet_probe()),
        ScenarioCapability::Nativeaot
        | ScenarioCapability::AndroidToolchain
        | ScenarioCapability::WebToolchain
        | ScenarioCapability::TargetDevice => Err(format!(
            "unsupported capability `{}` reached the host probe dispatcher",
            capability.as_str()
        )),
    }
}

fn register_gpu_probe(
    registry: &mut CapabilityProbeRegistry,
    result: ConcreteProbeResult<GpuDevice>,
) -> Result<(), String> {
    register_probe_result(
        registry,
        ScenarioCapability::Gpu,
        GPU_PROBE_ID,
        result,
        CapabilityProbeLease::from_gpu_probe,
    )
}

fn register_unix_editor_host_probe(
    registry: &mut CapabilityProbeRegistry,
    result: ConcreteProbeResult<(String, String)>,
) -> Result<(), String> {
    register_probe_result(
        registry,
        ScenarioCapability::UnixEditorHost,
        UNIX_EDITOR_HOST_PROBE_ID,
        result,
        |probe_id, facts, (operating_system, architecture)| {
            CapabilityProbeLease::from_unix_editor_host_probe(
                probe_id,
                facts,
                operating_system,
                architecture,
            )
        },
    )
}

fn register_native_ffi_probe(
    registry: &mut CapabilityProbeRegistry,
    result: ConcreteProbeResult<NativeFfiMarker>,
) -> Result<(), String> {
    register_probe_result(
        registry,
        ScenarioCapability::NativeFfi,
        NATIVE_FFI_PROBE_ID,
        result,
        CapabilityProbeLease::from_native_ffi_probe,
    )
}

fn register_dotnet_probe(
    registry: &mut CapabilityProbeRegistry,
    result: ConcreteProbeResult<Hostfxr>,
) -> Result<(), String> {
    register_probe_result(
        registry,
        ScenarioCapability::Dotnet,
        DOTNET_PROBE_ID,
        result,
        CapabilityProbeLease::from_dotnet_probe,
    )
}

fn register_probe_result<Owner>(
    registry: &mut CapabilityProbeRegistry,
    capability: ScenarioCapability,
    probe_id: &'static str,
    result: ConcreteProbeResult<Owner>,
    lease: impl FnOnce(
        &'static str,
        CapabilityProbeFacts,
        Owner,
    ) -> Result<CapabilityProbeLease, String>,
) -> Result<(), String> {
    match result {
        ConcreteProbeResult::Available { facts, owner } => match lease(probe_id, facts, owner) {
            Ok(lease) => registry.register_available(lease),
            Err(reason) => registry.register_failed(
                capability,
                probe_id,
                format!("probe produced invalid facts: {reason}"),
            ),
        },
        ConcreteProbeResult::Unavailable { reason } => {
            registry.register_unavailable(capability, probe_id, reason)
        }
        ConcreteProbeResult::Failed { reason } => {
            registry.register_failed(capability, probe_id, reason)
        }
    }
}

fn gpu_probe() -> ConcreteProbeResult<GpuDevice> {
    let device = match GpuDevice::new(None) {
        Ok(device) => device,
        Err(error) => return classify_gpu_error(error),
    };
    let backend = device.backend();
    let adapter = device.adapter_info();
    let facts = CapabilityProbeFacts::Gpu {
        backend_id: backend.id.get(),
        backend_name: backend.name.clone(),
        adapter_backend_index: adapter.backend_adapter_index,
        adapter_name: adapter.name.clone(),
        device_class: adapter.device_class,
        vendor_id: adapter.vendor_id,
        device_id: adapter.device_id,
        driver: adapter.driver.clone(),
        selection_attempt_count: device.selection_diagnostics().attempts.len(),
    };
    ConcreteProbeResult::Available {
        facts,
        owner: device,
    }
}

fn unix_editor_host_probe() -> ConcreteProbeResult<(String, String)> {
    unix_editor_host_probe_for(cfg!(unix), std::env::consts::OS, std::env::consts::ARCH)
}

fn unix_editor_host_probe_for(
    is_unix: bool,
    operating_system: &str,
    architecture: &str,
) -> ConcreteProbeResult<(String, String)> {
    if !is_unix {
        return ConcreteProbeResult::Unavailable {
            reason: format!(
                "editor execution requires a Unix host; observed {operating_system}/{architecture}"
            ),
        };
    }
    if operating_system.trim().is_empty() || architecture.trim().is_empty() {
        return ConcreteProbeResult::Failed {
            reason: "Unix host probe returned empty operating-system or architecture data"
                .to_owned(),
        };
    }
    let operating_system = operating_system.to_owned();
    let architecture = architecture.to_owned();
    ConcreteProbeResult::Available {
        facts: CapabilityProbeFacts::UnixEditorHost {
            operating_system: operating_system.clone(),
            architecture: architecture.clone(),
        },
        owner: (operating_system, architecture),
    }
}

fn classify_gpu_error(error: GpuError) -> ConcreteProbeResult<GpuDevice> {
    let reason = error.to_string();
    if matches!(error, GpuError::NoAdapter(_)) {
        ConcreteProbeResult::Unavailable { reason }
    } else {
        ConcreteProbeResult::Failed { reason }
    }
}

fn native_ffi_probe() -> ConcreteProbeResult<NativeFfiMarker> {
    let retained_marker = acacia_script_cs::acacia_ffi_main_program_marker as NativeFfiMarker;
    let _ = std::hint::black_box(retained_marker);
    let lookup = unsafe {
        acacia_dylib::main_program_symbol_value::<NativeFfiMarker>(NATIVE_FFI_SYMBOL_BYTES)
    };
    native_ffi_probe_from_lookup(lookup, || {
        let executable = std::env::current_exe()
            .map_err(|error| format!("current executable could not be resolved: {error}"))?;
        executable.canonicalize().map_err(|error| {
            format!(
                "`{}` could not be canonicalized: {error}",
                executable.display()
            )
        })
    })
}

fn native_ffi_probe_from_lookup(
    lookup: Result<Option<NativeFfiMarker>, String>,
    canonical_executable: impl FnOnce() -> Result<PathBuf, String>,
) -> ConcreteProbeResult<NativeFfiMarker> {
    let marker = match lookup {
        Ok(Some(marker)) => marker,
        Ok(None) => {
            return ConcreteProbeResult::Failed {
                reason: format!(
                    "main program does not export required symbol `{NATIVE_FFI_SYMBOL}`"
                ),
            };
        }
        Err(reason) => {
            return ConcreteProbeResult::Failed {
                reason: format!("main-program symbol lookup failed: {reason}"),
            };
        }
    };
    let abi_marker = marker();
    let expected = acacia_script_cs::host_marker::ACACIA_FFI_ABI_V1;
    if abi_marker != expected {
        return ConcreteProbeResult::Failed {
            reason: format!(
                "native FFI ABI marker mismatch: expected {expected:#010x}, observed \
                 {abi_marker:#010x}"
            ),
        };
    }
    let library_path = match canonical_executable() {
        Ok(path) if path.is_absolute() => path,
        Ok(path) => {
            return ConcreteProbeResult::Failed {
                reason: format!(
                    "canonical current executable path is not absolute: {}",
                    path.display()
                ),
            };
        }
        Err(reason) => {
            return ConcreteProbeResult::Failed {
                reason: format!("current executable path could not be canonicalized: {reason}"),
            };
        }
    };
    ConcreteProbeResult::Available {
        facts: CapabilityProbeFacts::NativeFfi {
            library_path,
            loaded_symbol: NATIVE_FFI_SYMBOL.to_owned(),
            abi_marker,
        },
        owner: marker,
    }
}

fn dotnet_probe() -> ConcreteProbeResult<Hostfxr> {
    dotnet_probe_from_discovery(
        discover_hostfxr(None),
        |path| path.canonicalize().map_err(|error| error.to_string()),
        Hostfxr::load,
    )
}

fn dotnet_probe_from_discovery<Owner>(
    discovery: Result<PathBuf, HostfxrError>,
    canonicalize: impl FnOnce(&Path) -> Result<PathBuf, String>,
    load: impl FnOnce(&Path) -> Result<Owner, HostfxrError>,
) -> ConcreteProbeResult<Owner> {
    let discovered_path = match discovery {
        Ok(path) => path,
        Err(HostfxrError::NotFound(reason)) => {
            return ConcreteProbeResult::Unavailable {
                reason: format!("hostfxr was not discovered: {reason}"),
            };
        }
        Err(error) => {
            return ConcreteProbeResult::Failed {
                reason: format!("hostfxr discovery failed: {error}"),
            };
        }
    };
    let host_path = match canonicalize(&discovered_path) {
        Ok(path) => path,
        Err(reason) => {
            return ConcreteProbeResult::Failed {
                reason: format!(
                    "discovered hostfxr path `{}` could not be canonicalized: {reason}",
                    discovered_path.display()
                ),
            };
        }
    };
    let runtime_version = match hostfxr_runtime_version(&host_path) {
        Ok(version) => version,
        Err(reason) => {
            return ConcreteProbeResult::Failed { reason };
        }
    };
    let owner = match load(&host_path) {
        Ok(owner) => owner,
        Err(error) => {
            return ConcreteProbeResult::Failed {
                reason: format!(
                    "canonical hostfxr `{}` could not be loaded: {error}",
                    host_path.display()
                ),
            };
        }
    };
    ConcreteProbeResult::Available {
        facts: CapabilityProbeFacts::Dotnet {
            host_path,
            runtime_version,
        },
        owner,
    }
}

fn hostfxr_runtime_version(host_path: &Path) -> Result<String, String> {
    if !host_path.is_absolute() {
        return Err(format!(
            "canonical hostfxr path is not absolute: {}",
            host_path.display()
        ));
    }
    let library_name = host_path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| "canonical hostfxr path has no UTF-8 library name".to_owned())?;
    if library_name != hostfxr_library_name() {
        return Err(format!(
            "canonical hostfxr path ends in `{library_name}`, expected `{}`",
            hostfxr_library_name()
        ));
    }
    let version_directory = host_path
        .parent()
        .ok_or_else(|| "canonical hostfxr path has no version directory".to_owned())?;
    let runtime_version = version_directory
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|version| !version.trim().is_empty())
        .ok_or_else(|| "canonical hostfxr path has no UTF-8 runtime version".to_owned())?;
    let fxr_directory = version_directory
        .parent()
        .ok_or_else(|| "canonical hostfxr path has no `fxr` directory".to_owned())?;
    if fxr_directory.file_name().and_then(|name| name.to_str()) != Some("fxr") {
        return Err(format!(
            "canonical hostfxr path is outside `host/fxr/<version>`: {}",
            host_path.display()
        ));
    }
    let host_directory = fxr_directory
        .parent()
        .ok_or_else(|| "canonical hostfxr path has no `host` directory".to_owned())?;
    if host_directory.file_name().and_then(|name| name.to_str()) != Some("host") {
        return Err(format!(
            "canonical hostfxr path is outside `host/fxr/<version>`: {}",
            host_path.display()
        ));
    }
    Ok(runtime_version.to_owned())
}

const fn hostfxr_library_name() -> &'static str {
    #[cfg(target_os = "windows")]
    {
        "hostfxr.dll"
    }
    #[cfg(target_os = "macos")]
    {
        "libhostfxr.dylib"
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        "libhostfxr.so"
    }
}

#[cfg(test)]
mod tests;
