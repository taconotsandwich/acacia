use std::cmp::Ordering;
use std::fmt;
use std::sync::Arc;

use acacia_ecs::Resource;
use acacia_rhi::{
    AdapterInfo, AdapterRequest, AdapterSelection, BackendId, DeviceClass, DeviceDescriptor,
    DevicePreference, Fact, GraphicsRequirements, OpenedDevice, RhiBackendFactory,
    SharedSurfaceTarget, SoftwareAdapterPolicy,
};

use crate::GpuError;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartupBackend {
    Auto,
    Named(String),
}

impl Default for StartupBackend {
    fn default() -> Self {
        Self::Auto
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GraphicsSelection {
    pub startup: StartupBackend,
    pub adapter: AdapterSelection,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BackendRequirements {
    pub required: GraphicsRequirements,
    pub optional_features: acacia_rhi::GraphicsFeatures,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphicsConfig {
    pub selection: GraphicsSelection,
    pub requirements: BackendRequirements,
}

impl Resource for GraphicsConfig {}

impl Default for GraphicsConfig {
    fn default() -> Self {
        Self {
            selection: GraphicsSelection::default(),
            requirements: BackendRequirements {
                required: GraphicsRequirements::default(),
                optional_features: acacia_rhi::GraphicsFeatures::all(),
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkedBackend {
    pub id: BackendId,
    pub name: String,
}

#[derive(Clone)]
pub struct BackendRegistration {
    descriptor: LinkedBackend,
    factory: Arc<dyn RhiBackendFactory>,
}

impl std::fmt::Debug for BackendRegistration {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("BackendRegistration")
            .field("descriptor", &self.descriptor)
            .finish_non_exhaustive()
    }
}

impl BackendRegistration {
    pub fn new(
        name: impl Into<String>,
        factory: Arc<dyn RhiBackendFactory>,
    ) -> Result<Self, GpuError> {
        let name = name.into();
        if name.is_empty()
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        {
            return Err(GpuError::InvalidBackendRegistration(format!(
                "backend name '{name}' must use lowercase ASCII letters, digits, or '-'"
            )));
        }
        Ok(Self {
            descriptor: LinkedBackend {
                id: factory.backend_id(),
                name,
            },
            factory,
        })
    }

    #[must_use]
    pub fn descriptor(&self) -> &LinkedBackend {
        &self.descriptor
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectionOutcome {
    EnumerationFailed(String),
    BackendIdentityMismatch { reported: BackendId },
    RejectedBySoftwarePolicy,
    RejectedByAdapterIndex,
    MissingRequirements,
    OpenFailed(String),
    Selected,
}

impl fmt::Display for SelectionOutcome {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EnumerationFailed(reason) => write!(formatter, "enumeration failed: {reason}"),
            Self::BackendIdentityMismatch { reported } => write!(
                formatter,
                "adapter reported backend ID {:#x}",
                reported.get()
            ),
            Self::RejectedBySoftwarePolicy => formatter.write_str("rejected by software policy"),
            Self::RejectedByAdapterIndex => formatter.write_str("rejected by adapter index"),
            Self::MissingRequirements => formatter.write_str("missing required capabilities"),
            Self::OpenFailed(reason) => write!(formatter, "device open failed: {reason}"),
            Self::Selected => formatter.write_str("selected"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectionAttempt {
    pub backend: LinkedBackend,
    pub adapter: Option<AdapterInfo>,
    pub outcome: SelectionOutcome,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SelectionDiagnostics {
    pub attempts: Vec<SelectionAttempt>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SelectionFailure {
    pub diagnostics: SelectionDiagnostics,
}

impl fmt::Display for SelectionFailure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.diagnostics.attempts.is_empty() {
            return formatter.write_str("no adapter attempts were recorded");
        }
        for (index, attempt) in self.diagnostics.attempts.iter().enumerate() {
            if index > 0 {
                formatter.write_str("; ")?;
            }
            write!(formatter, "{}", attempt.backend.name)?;
            if let Some(adapter) = &attempt.adapter {
                write!(
                    formatter,
                    "[{}] '{}'",
                    adapter.backend_adapter_index, adapter.name
                )?;
            }
            write!(formatter, ": {}", attempt.outcome)?;
        }
        Ok(())
    }
}

pub struct SelectedDevice {
    pub backend: LinkedBackend,
    pub opened: OpenedDevice,
    pub diagnostics: SelectionDiagnostics,
}

#[derive(Default)]
pub struct BackendRegistry {
    registrations: Vec<BackendRegistration>,
}

impl BackendRegistry {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, registration: BackendRegistration) -> Result<(), GpuError> {
        if self.registrations.iter().any(|existing| {
            existing.descriptor.id == registration.descriptor.id
                || existing.descriptor.name == registration.descriptor.name
        }) {
            return Err(GpuError::InvalidBackendRegistration(format!(
                "backend '{}' duplicates a linked name or ID",
                registration.descriptor.name
            )));
        }
        self.registrations.push(registration);
        Ok(())
    }

    pub fn with_linked_backends() -> Result<Self, GpuError> {
        let registry = Self::new();
        #[cfg(any(feature = "metal", feature = "wgpu"))]
        let mut registry = registry;
        #[cfg(feature = "metal")]
        registry.register(BackendRegistration::new(
            "metal",
            Arc::new(acacia_rhi_metal::MetalBackendFactory::new()),
        )?)?;
        #[cfg(feature = "wgpu")]
        registry.register(BackendRegistration::new(
            "wgpu",
            Arc::new(acacia_rhi_wgpu::WgpuBackendFactory::new()),
        )?)?;
        Ok(registry)
    }

    #[must_use]
    pub fn linked_backends(&self) -> Vec<LinkedBackend> {
        self.registrations
            .iter()
            .map(|registration| registration.descriptor.clone())
            .collect()
    }

    pub async fn select_and_open(
        &self,
        surface: Option<SharedSurfaceTarget>,
        requirements: BackendRequirements,
        selection: &GraphicsSelection,
    ) -> Result<SelectedDevice, GpuError> {
        if self.registrations.is_empty() {
            return Err(GpuError::NoBackendLinked);
        }
        let registrations = self.selected_registrations(&selection.startup)?;
        let mut diagnostics = SelectionDiagnostics::default();
        let mut candidates = Vec::new();

        for (registration_order, registration) in registrations.into_iter().enumerate() {
            match registration
                .factory
                .enumerate_adapters(surface.clone())
                .await
            {
                Ok(adapters) => {
                    for adapter in adapters {
                        if adapter.backend != registration.descriptor.id {
                            diagnostics.attempts.push(SelectionAttempt {
                                backend: registration.descriptor.clone(),
                                adapter: Some(adapter.clone()),
                                outcome: SelectionOutcome::BackendIdentityMismatch {
                                    reported: adapter.backend,
                                },
                            });
                            continue;
                        }
                        let rejected =
                            rejection_reason(&adapter, &requirements.required, selection.adapter);
                        if let Some(outcome) = rejected {
                            diagnostics.attempts.push(SelectionAttempt {
                                backend: registration.descriptor.clone(),
                                adapter: Some(adapter),
                                outcome,
                            });
                        } else {
                            candidates.push(Candidate {
                                registration,
                                registration_order,
                                adapter,
                            });
                        }
                    }
                }
                Err(error) => diagnostics.attempts.push(SelectionAttempt {
                    backend: registration.descriptor.clone(),
                    adapter: None,
                    outcome: SelectionOutcome::EnumerationFailed(error.to_string()),
                }),
            }
        }

        candidates.sort_by(|left, right| compare_candidates(left, right, selection.adapter));
        for candidate in candidates {
            let request = AdapterRequest {
                adapter_index: candidate.adapter.backend_adapter_index,
                compatible_surface: surface.clone(),
                device: DeviceDescriptor {
                    label: Some("acacia graphics device".to_string()),
                    requirements: requirements.required.clone(),
                    optional_features: requirements.optional_features,
                },
            };
            match candidate.registration.factory.open_device(request).await {
                Ok(opened) => {
                    diagnostics.attempts.push(SelectionAttempt {
                        backend: candidate.registration.descriptor.clone(),
                        adapter: Some(opened.adapter.clone()),
                        outcome: SelectionOutcome::Selected,
                    });
                    return Ok(SelectedDevice {
                        backend: candidate.registration.descriptor.clone(),
                        opened,
                        diagnostics,
                    });
                }
                Err(error) => diagnostics.attempts.push(SelectionAttempt {
                    backend: candidate.registration.descriptor.clone(),
                    adapter: Some(candidate.adapter),
                    outcome: SelectionOutcome::OpenFailed(error.to_string()),
                }),
            }
        }
        Err(GpuError::NoAdapter(SelectionFailure { diagnostics }))
    }

    fn selected_registrations(
        &self,
        startup: &StartupBackend,
    ) -> Result<Vec<&BackendRegistration>, GpuError> {
        match startup {
            StartupBackend::Auto => Ok(self.registrations.iter().collect()),
            StartupBackend::Named(name) => self
                .registrations
                .iter()
                .find(|registration| registration.descriptor.name == *name)
                .map(|registration| vec![registration])
                .ok_or_else(|| GpuError::BackendNotLinked(name.clone())),
        }
    }
}

struct Candidate<'a> {
    registration: &'a BackendRegistration,
    registration_order: usize,
    adapter: AdapterInfo,
}

fn rejection_reason(
    adapter: &AdapterInfo,
    requirements: &GraphicsRequirements,
    selection: AdapterSelection,
) -> Option<SelectionOutcome> {
    let is_software = adapter.device_class == DeviceClass::Software;
    let rejected_by_software = match selection.software {
        SoftwareAdapterPolicy::Forbid => is_software,
        SoftwareAdapterPolicy::AllowFallback => false,
        SoftwareAdapterPolicy::Require => !is_software,
    };
    if rejected_by_software {
        return Some(SelectionOutcome::RejectedBySoftwarePolicy);
    }
    if selection
        .forced_adapter_index
        .is_some_and(|index| index != adapter.backend_adapter_index)
    {
        return Some(SelectionOutcome::RejectedByAdapterIndex);
    }
    if !requirements.is_satisfied_by(&adapter.capabilities) {
        return Some(SelectionOutcome::MissingRequirements);
    }
    None
}

fn compare_candidates(
    left: &Candidate<'_>,
    right: &Candidate<'_>,
    selection: AdapterSelection,
) -> Ordering {
    candidate_rank(&left.adapter, selection)
        .cmp(&candidate_rank(&right.adapter, selection))
        .then_with(|| left.registration_order.cmp(&right.registration_order))
        .then_with(|| {
            left.adapter
                .backend_adapter_index
                .cmp(&right.adapter.backend_adapter_index)
        })
}

fn candidate_rank(adapter: &AdapterInfo, selection: AdapterSelection) -> (u8, u8, u8, u8) {
    let software_fallback = u8::from(
        selection.software == SoftwareAdapterPolicy::AllowFallback
            && adapter.device_class == DeviceClass::Software,
    );
    let power = match (selection.preference, adapter.power_class.value()) {
        (DevicePreference::Performance, Some(acacia_rhi::PowerClass::Performance))
        | (DevicePreference::Efficiency, Some(acacia_rhi::PowerClass::Efficiency)) => 0,
        (DevicePreference::Auto, Some(acacia_rhi::PowerClass::Balanced)) => 0,
        (_, Some(acacia_rhi::PowerClass::Variable)) => 1,
        (_, Some(_)) => 2,
        (_, None) => 3,
    };
    let class = match selection.preference {
        DevicePreference::Efficiency => efficiency_rank(adapter.device_class),
        DevicePreference::Auto | DevicePreference::Performance => {
            performance_rank(adapter.device_class)
        }
    };
    let fact_quality = match &adapter.address_space {
        Fact::Exact(_) => 0,
        Fact::Estimated(_) => 1,
        Fact::Inferred(_) => 2,
        Fact::Unavailable => 3,
    };
    (software_fallback, power, class, fact_quality)
}

const fn performance_rank(class: DeviceClass) -> u8 {
    match class {
        DeviceClass::Discrete => 0,
        DeviceClass::External => 1,
        DeviceClass::Integrated => 2,
        DeviceClass::Virtual => 3,
        DeviceClass::Other => 4,
        DeviceClass::Unknown => 5,
        DeviceClass::Software => 6,
    }
}

const fn efficiency_rank(class: DeviceClass) -> u8 {
    match class {
        DeviceClass::Integrated => 0,
        DeviceClass::External => 1,
        DeviceClass::Discrete => 2,
        DeviceClass::Virtual => 3,
        DeviceClass::Other => 4,
        DeviceClass::Unknown => 5,
        DeviceClass::Software => 6,
    }
}

#[cfg(test)]
mod tests;
