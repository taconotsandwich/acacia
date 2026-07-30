mod containment;
mod target_device;
mod toolchain;

use std::{
    fmt,
    path::{Path, PathBuf},
    rc::Rc,
};

use acacia_gpu::GpuDevice;
use acacia_script_cs::hosting::hostfxr::Hostfxr;

use crate::contract::{PlatformTarget, ScenarioCapability};

pub use containment::{
    CompleteDescendantContainmentFacts, ProcessContainmentBackend,
    COMPLETE_DESCENDANT_CONTAINMENT_OWNER_ID,
};
pub(crate) use target_device::TargetDeviceOwner;
pub(crate) use toolchain::{
    AndroidNdkExecutableIdentities, AndroidToolchainOwner, WebToolchainOwner,
};

pub(crate) type NativeFfiMarker = extern "C" fn() -> u32;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CapabilityProbeFacts {
    Gpu {
        backend_id: u64,
        backend_name: String,
        adapter_backend_index: u32,
        adapter_name: String,
        device_class: acacia_gpu::DeviceClass,
        vendor_id: Option<u32>,
        device_id: Option<u32>,
        driver: Option<String>,
        selection_attempt_count: usize,
    },
    UnixEditorHost {
        operating_system: String,
        architecture: String,
    },
    CompleteDescendantContainment(CompleteDescendantContainmentFacts),
    NativeFfi {
        library_path: PathBuf,
        loaded_symbol: String,
        abi_marker: u32,
    },
    Dotnet {
        host_path: PathBuf,
        runtime_version: String,
    },
    Nativeaot {
        artifact_path: PathBuf,
        target_triple: String,
    },
    AndroidToolchain {
        sdk_root: PathBuf,
        ndk_root: PathBuf,
        rustc_path: PathBuf,
        target: String,
    },
    WebToolchain {
        rustc_path: PathBuf,
        target: String,
    },
    TargetDevice {
        target: PlatformTarget,
        runner: String,
        device_id: String,
    },
}

impl CapabilityProbeFacts {
    #[must_use]
    pub const fn capability(&self) -> ScenarioCapability {
        match self {
            Self::Gpu { .. } => ScenarioCapability::Gpu,
            Self::UnixEditorHost { .. } => ScenarioCapability::UnixEditorHost,
            Self::CompleteDescendantContainment(_) => {
                ScenarioCapability::CompleteDescendantContainment
            }
            Self::NativeFfi { .. } => ScenarioCapability::NativeFfi,
            Self::Dotnet { .. } => ScenarioCapability::Dotnet,
            Self::Nativeaot { .. } => ScenarioCapability::Nativeaot,
            Self::AndroidToolchain { .. } => ScenarioCapability::AndroidToolchain,
            Self::WebToolchain { .. } => ScenarioCapability::WebToolchain,
            Self::TargetDevice { .. } => ScenarioCapability::TargetDevice,
        }
    }

    fn validate(&self) -> Result<(), String> {
        match self {
            Self::Gpu {
                backend_id,
                backend_name,
                adapter_name,
                driver,
                selection_attempt_count,
                ..
            } => {
                if *backend_id == 0 {
                    return Err("GPU capability probe backend ID must not be zero".to_owned());
                }
                if *selection_attempt_count == 0 {
                    return Err(
                        "GPU capability probe must retain at least one selection attempt"
                            .to_owned(),
                    );
                }
                require_strings([backend_name, adapter_name])?;
                if let Some(driver) = driver {
                    require_strings([driver])?;
                }
                Ok(())
            }
            Self::UnixEditorHost {
                operating_system,
                architecture,
            } => require_strings([operating_system, architecture]),
            Self::CompleteDescendantContainment(facts) => facts.validate(),
            Self::NativeFfi {
                library_path,
                loaded_symbol,
                abi_marker,
            } => {
                require_absolute_paths([library_path.as_path()])?;
                require_strings([loaded_symbol])?;
                if *abi_marker != acacia_script_cs::host_marker::ACACIA_FFI_ABI_V1 {
                    return Err(format!(
                        "native FFI capability probe ABI marker must be {:#010x}",
                        acacia_script_cs::host_marker::ACACIA_FFI_ABI_V1
                    ));
                }
                Ok(())
            }
            Self::Dotnet {
                host_path,
                runtime_version,
            } => {
                require_absolute_paths([host_path.as_path()])?;
                require_strings([runtime_version])
            }
            Self::Nativeaot {
                artifact_path,
                target_triple,
            } => {
                require_absolute_paths([artifact_path.as_path()])?;
                require_strings([target_triple])
            }
            Self::AndroidToolchain {
                sdk_root,
                ndk_root,
                rustc_path,
                target,
            } => {
                require_absolute_paths([
                    sdk_root.as_path(),
                    ndk_root.as_path(),
                    rustc_path.as_path(),
                ])?;
                if target != "aarch64-linux-android" {
                    return Err(
                        "Android capability probe target must be `aarch64-linux-android`"
                            .to_owned(),
                    );
                }
                Ok(())
            }
            Self::WebToolchain { rustc_path, target } => {
                require_absolute_paths([rustc_path.as_path()])?;
                if target != "wasm32-unknown-unknown" {
                    return Err(
                        "web capability probe target must be `wasm32-unknown-unknown`".to_owned(),
                    );
                }
                Ok(())
            }
            Self::TargetDevice {
                target,
                runner,
                device_id,
            } => {
                if !matches!(
                    target,
                    PlatformTarget::Windows | PlatformTarget::Ios | PlatformTarget::Android
                ) {
                    return Err(
                        "target-device probe must identify Windows, iOS, or Android".to_owned()
                    );
                }
                require_strings([runner, device_id])
            }
        }
    }
}

fn require_strings<const N: usize>(values: [&String; N]) -> Result<(), String> {
    if values.iter().any(|value| value.trim().is_empty()) {
        Err("capability probe fact strings must not be empty".to_owned())
    } else {
        Ok(())
    }
}

fn require_absolute_paths<const N: usize>(paths: [&Path; N]) -> Result<(), String> {
    if paths.iter().any(|path| !path.is_absolute()) {
        Err("capability probe fact paths must be absolute".to_owned())
    } else {
        Ok(())
    }
}

#[cfg(test)]
pub(crate) trait SyntheticLeaseOwner: 'static {}

#[cfg(test)]
impl<Owner: 'static> SyntheticLeaseOwner for Owner {}

#[derive(Clone)]
enum CapabilityLeaseOwner {
    Gpu(Rc<GpuDevice>),
    UnixEditorHost(Rc<UnixEditorHostOwner>),
    CompleteDescendantContainment(Rc<containment::CompleteDescendantContainmentOwner>),
    NativeFfi(Rc<NativeFfiMarker>),
    Dotnet(Rc<Hostfxr>),
    AndroidToolchain(Rc<AndroidToolchainOwner>),
    WebToolchain(Rc<WebToolchainOwner>),
    TargetDevice(Rc<TargetDeviceOwner>),
    #[cfg(test)]
    Synthetic {
        capability: ScenarioCapability,
        owner: Rc<dyn SyntheticLeaseOwner>,
    },
}

impl CapabilityLeaseOwner {
    const fn capability(&self) -> ScenarioCapability {
        match self {
            Self::Gpu(_) => ScenarioCapability::Gpu,
            Self::UnixEditorHost(_) => ScenarioCapability::UnixEditorHost,
            Self::CompleteDescendantContainment(_) => {
                ScenarioCapability::CompleteDescendantContainment
            }
            Self::NativeFfi(_) => ScenarioCapability::NativeFfi,
            Self::Dotnet(_) => ScenarioCapability::Dotnet,
            Self::AndroidToolchain(_) => ScenarioCapability::AndroidToolchain,
            Self::WebToolchain(_) => ScenarioCapability::WebToolchain,
            Self::TargetDevice(_) => ScenarioCapability::TargetDevice,
            #[cfg(test)]
            Self::Synthetic { capability, .. } => *capability,
        }
    }

    fn strong_count(&self) -> usize {
        match self {
            Self::Gpu(owner) => Rc::strong_count(owner),
            Self::UnixEditorHost(owner) => Rc::strong_count(owner),
            Self::CompleteDescendantContainment(owner) => Rc::strong_count(owner),
            Self::NativeFfi(owner) => Rc::strong_count(owner),
            Self::Dotnet(owner) => Rc::strong_count(owner),
            Self::AndroidToolchain(owner) => Rc::strong_count(owner),
            Self::WebToolchain(owner) => Rc::strong_count(owner),
            Self::TargetDevice(owner) => Rc::strong_count(owner),
            #[cfg(test)]
            Self::Synthetic { owner, .. } => Rc::strong_count(owner),
        }
    }

    fn ptr_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Gpu(left), Self::Gpu(right)) => Rc::ptr_eq(left, right),
            (Self::UnixEditorHost(left), Self::UnixEditorHost(right)) => Rc::ptr_eq(left, right),
            (
                Self::CompleteDescendantContainment(left),
                Self::CompleteDescendantContainment(right),
            ) => Rc::ptr_eq(left, right),
            (Self::NativeFfi(left), Self::NativeFfi(right)) => Rc::ptr_eq(left, right),
            (Self::Dotnet(left), Self::Dotnet(right)) => Rc::ptr_eq(left, right),
            (Self::AndroidToolchain(left), Self::AndroidToolchain(right)) => {
                Rc::ptr_eq(left, right)
            }
            (Self::WebToolchain(left), Self::WebToolchain(right)) => Rc::ptr_eq(left, right),
            (Self::TargetDevice(left), Self::TargetDevice(right)) => Rc::ptr_eq(left, right),
            #[cfg(test)]
            (
                Self::Synthetic {
                    capability: left_capability,
                    owner: left,
                },
                Self::Synthetic {
                    capability: right_capability,
                    owner: right,
                },
            ) => left_capability == right_capability && Rc::ptr_eq(left, right),
            _ => false,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct UnixEditorHostOwner {
    operating_system: String,
    architecture: String,
}

#[derive(Clone)]
pub struct CapabilityProbeLease {
    capability: ScenarioCapability,
    probe_id: String,
    facts: CapabilityProbeFacts,
    owner: CapabilityLeaseOwner,
}

impl CapabilityProbeLease {
    pub(crate) fn from_gpu_probe(
        probe_id: impl Into<String>,
        facts: CapabilityProbeFacts,
        device: GpuDevice,
    ) -> Result<Self, String> {
        let lease = Self::from_typed_probe(
            ScenarioCapability::Gpu,
            probe_id,
            facts,
            CapabilityLeaseOwner::Gpu(Rc::new(device)),
        )?;
        lease.validate_gpu_device_facts()?;
        Ok(lease)
    }

    pub(crate) fn from_unix_editor_host_probe(
        probe_id: impl Into<String>,
        facts: CapabilityProbeFacts,
        operating_system: String,
        architecture: String,
    ) -> Result<Self, String> {
        let owner = UnixEditorHostOwner {
            operating_system,
            architecture,
        };
        let lease = Self::from_typed_probe(
            ScenarioCapability::UnixEditorHost,
            probe_id,
            facts,
            CapabilityLeaseOwner::UnixEditorHost(Rc::new(owner)),
        )?;
        lease.validate_unix_editor_host_facts()?;
        Ok(lease)
    }

    pub(crate) fn from_native_ffi_probe(
        probe_id: impl Into<String>,
        facts: CapabilityProbeFacts,
        marker: NativeFfiMarker,
    ) -> Result<Self, String> {
        let lease = Self::from_typed_probe(
            ScenarioCapability::NativeFfi,
            probe_id,
            facts,
            CapabilityLeaseOwner::NativeFfi(Rc::new(marker)),
        )?;
        lease.validate_native_ffi_marker()?;
        Ok(lease)
    }

    pub(crate) fn from_dotnet_probe(
        probe_id: impl Into<String>,
        facts: CapabilityProbeFacts,
        hostfxr: Hostfxr,
    ) -> Result<Self, String> {
        Self::from_typed_probe(
            ScenarioCapability::Dotnet,
            probe_id,
            facts,
            CapabilityLeaseOwner::Dotnet(Rc::new(hostfxr)),
        )
    }

    #[cfg(test)]
    pub(crate) fn from_probe<Owner: 'static>(
        capability: ScenarioCapability,
        probe_id: impl Into<String>,
        facts: CapabilityProbeFacts,
        owner: Owner,
    ) -> Result<Self, String> {
        let owner: Rc<dyn SyntheticLeaseOwner> = Rc::new(owner);
        Self::from_typed_probe(
            capability,
            probe_id,
            facts,
            CapabilityLeaseOwner::Synthetic { capability, owner },
        )
    }

    fn from_typed_probe(
        capability: ScenarioCapability,
        probe_id: impl Into<String>,
        facts: CapabilityProbeFacts,
        owner: CapabilityLeaseOwner,
    ) -> Result<Self, String> {
        let probe_id = probe_id.into();
        if probe_id.trim().is_empty() {
            return Err("capability probe ID must not be empty".to_owned());
        }
        facts.validate()?;
        if facts.capability() != capability {
            return Err(format!(
                "capability probe facts describe `{}`, not `{}`",
                facts.capability().as_str(),
                capability.as_str()
            ));
        }
        if owner.capability() != capability {
            return Err(format!(
                "capability probe owner retains `{}`, not `{}`",
                owner.capability().as_str(),
                capability.as_str()
            ));
        }
        Ok(Self {
            capability,
            probe_id,
            facts,
            owner,
        })
    }

    #[must_use]
    pub const fn capability(&self) -> ScenarioCapability {
        self.capability
    }

    #[must_use]
    pub fn probe_id(&self) -> &str {
        &self.probe_id
    }

    #[must_use]
    pub const fn facts(&self) -> &CapabilityProbeFacts {
        &self.facts
    }

    pub(crate) fn gpu_device(&self) -> Result<Rc<GpuDevice>, String> {
        self.validate_access(ScenarioCapability::Gpu)?;
        let CapabilityLeaseOwner::Gpu(device) = &self.owner else {
            return Err(self.wrong_owner_error(ScenarioCapability::Gpu));
        };
        self.validate_gpu_device_facts()?;
        Ok(Rc::clone(device))
    }

    #[allow(
        dead_code,
        reason = "used by native FFI acceptance adapters that consume the retained marker"
    )]
    pub(crate) fn native_ffi_marker(&self) -> Result<Rc<NativeFfiMarker>, String> {
        self.validate_access(ScenarioCapability::NativeFfi)?;
        let CapabilityLeaseOwner::NativeFfi(marker) = &self.owner else {
            return Err(self.wrong_owner_error(ScenarioCapability::NativeFfi));
        };
        self.validate_native_ffi_marker()?;
        Ok(Rc::clone(marker))
    }

    #[allow(
        dead_code,
        reason = "used by editor acceptance adapters that consume the retained host qualification"
    )]
    pub(crate) fn unix_editor_host(&self) -> Result<(String, String), String> {
        self.validate_access(ScenarioCapability::UnixEditorHost)?;
        let CapabilityLeaseOwner::UnixEditorHost(owner) = &self.owner else {
            return Err(self.wrong_owner_error(ScenarioCapability::UnixEditorHost));
        };
        self.validate_unix_editor_host_facts()?;
        Ok((owner.operating_system.clone(), owner.architecture.clone()))
    }

    #[allow(
        dead_code,
        reason = "used by managed acceptance adapters that consume the retained hostfxr"
    )]
    pub(crate) fn hostfxr(&self) -> Result<Rc<Hostfxr>, String> {
        self.validate_access(ScenarioCapability::Dotnet)?;
        let CapabilityLeaseOwner::Dotnet(hostfxr) = &self.owner else {
            return Err(self.wrong_owner_error(ScenarioCapability::Dotnet));
        };
        Ok(Rc::clone(hostfxr))
    }

    fn validate_access(&self, requested: ScenarioCapability) -> Result<(), String> {
        if self.capability != requested {
            return Err(format!(
                "capability probe `{}` leases `{}`, not requested `{}`",
                self.probe_id,
                self.capability.as_str(),
                requested.as_str()
            ));
        }
        if self.facts.capability() != requested {
            return Err(format!(
                "capability probe `{}` facts describe `{}`, not requested `{}`",
                self.probe_id,
                self.facts.capability().as_str(),
                requested.as_str()
            ));
        }
        if self.owner.capability() != requested {
            return Err(self.wrong_owner_error(requested));
        }
        Ok(())
    }

    fn wrong_owner_error(&self, requested: ScenarioCapability) -> String {
        format!(
            "capability probe `{}` does not retain the typed `{}` owner",
            self.probe_id,
            requested.as_str()
        )
    }

    fn validate_gpu_device_facts(&self) -> Result<(), String> {
        let (
            CapabilityProbeFacts::Gpu {
                backend_id,
                backend_name,
                adapter_backend_index,
                adapter_name,
                device_class,
                vendor_id,
                device_id,
                driver,
                selection_attempt_count,
            },
            CapabilityLeaseOwner::Gpu(device),
        ) = (&self.facts, &self.owner)
        else {
            return Err(self.wrong_owner_error(ScenarioCapability::Gpu));
        };
        let backend = device.backend();
        let adapter = device.adapter_info();
        let facts_match = *backend_id == backend.id.get()
            && backend_name == &backend.name
            && *adapter_backend_index == adapter.backend_adapter_index
            && adapter_name == &adapter.name
            && *device_class == adapter.device_class
            && *vendor_id == adapter.vendor_id
            && *device_id == adapter.device_id
            && driver == &adapter.driver
            && *selection_attempt_count == device.selection_diagnostics().attempts.len();
        if facts_match {
            Ok(())
        } else {
            Err(format!(
                "capability probe `{}` GPU facts do not exactly describe its retained device",
                self.probe_id
            ))
        }
    }

    fn validate_unix_editor_host_facts(&self) -> Result<(), String> {
        let (
            CapabilityProbeFacts::UnixEditorHost {
                operating_system,
                architecture,
            },
            CapabilityLeaseOwner::UnixEditorHost(owner),
        ) = (&self.facts, &self.owner)
        else {
            return Err(self.wrong_owner_error(ScenarioCapability::UnixEditorHost));
        };
        if operating_system != &owner.operating_system || architecture != &owner.architecture {
            return Err(format!(
                "capability probe `{}` Unix editor host facts do not match its retained owner",
                self.probe_id
            ));
        }
        Ok(())
    }

    fn validate_native_ffi_marker(&self) -> Result<(), String> {
        let (
            CapabilityProbeFacts::NativeFfi { abi_marker, .. },
            CapabilityLeaseOwner::NativeFfi(marker),
        ) = (&self.facts, &self.owner)
        else {
            return Err(self.wrong_owner_error(ScenarioCapability::NativeFfi));
        };
        let retained_marker = marker();
        if retained_marker == *abi_marker {
            Ok(())
        } else {
            Err(format!(
                "capability probe `{}` native FFI owner returned {retained_marker:#010x}, \
                 but its facts report {abi_marker:#010x}",
                self.probe_id
            ))
        }
    }

    #[cfg(test)]
    pub(crate) fn synthetic_owner(&self) -> Result<Rc<dyn SyntheticLeaseOwner>, String> {
        let CapabilityLeaseOwner::Synthetic { owner, .. } = &self.owner else {
            return Err(format!(
                "capability probe `{}` retains a production typed owner",
                self.probe_id
            ));
        };
        Ok(Rc::clone(owner))
    }
}

impl fmt::Debug for CapabilityProbeLease {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CapabilityProbeLease")
            .field("capability", &self.capability)
            .field("probe_id", &self.probe_id)
            .field("facts", &self.facts)
            .field("lease_owners", &self.owner.strong_count())
            .finish()
    }
}

impl PartialEq for CapabilityProbeLease {
    fn eq(&self, other: &Self) -> bool {
        self.capability == other.capability
            && self.probe_id == other.probe_id
            && self.facts == other.facts
            && self.owner.ptr_eq(&other.owner)
    }
}

impl Eq for CapabilityProbeLease {}
