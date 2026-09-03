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

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BackendRequirements {
    pub required: GraphicsRequirements,
    pub optional_features: acacia_rhi::GraphicsFeatures,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphicsConfig {
    pub adapter: AdapterSelection,
    pub requirements: BackendRequirements,
}

impl Resource for GraphicsConfig {}

impl Default for GraphicsConfig {
    fn default() -> Self {
        Self {
            adapter: AdapterSelection::default(),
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
pub(crate) struct BackendProvider {
    descriptor: LinkedBackend,
    factory: Arc<dyn RhiBackendFactory>,
}

impl std::fmt::Debug for BackendProvider {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("BackendProvider")
            .field("descriptor", &self.descriptor)
            .finish_non_exhaustive()
    }
}

impl BackendProvider {
    pub(crate) fn new(
        name: impl Into<String>,
        factory: Arc<dyn RhiBackendFactory>,
    ) -> Result<Self, GpuError> {
        let name = name.into();
        if name.is_empty()
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        {
            return Err(GpuError::InvalidBackend(format!(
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

    /// Construct the backend the target links.
    ///
    /// Each target has one native backend -- Metal on macOS, Vulkan on Linux
    /// and Windows -- and `wgpu` swaps the portable wrapper in for it. The
    /// remaining targets (web, Android, iOS) have no native backend here, so
    /// they get wgpu whether or not the feature is on. `metal` is the older
    /// spelling of "keep the native backend even though `wgpu` is enabled" and
    /// is inert away from macOS.
    ///
    /// The three arms below are disjoint and exhaustive over every combination
    /// of target and feature; a missing arm shows up as a "mismatched types"
    /// error on this function rather than as a link failure.
    pub(crate) fn linked() -> Result<Self, GpuError> {
        #[cfg(all(target_os = "macos", any(not(feature = "wgpu"), feature = "metal")))]
        {
            Self::new(
                "metal",
                Arc::new(acacia_rhi_metal::MetalBackendFactory::new()),
            )
        }
        #[cfg(all(any(target_os = "linux", target_os = "windows"), not(feature = "wgpu")))]
        {
            Self::new("ash", Arc::new(acacia_rhi_ash::AshBackendFactory::new()))
        }
        #[cfg(any(
            all(target_os = "macos", feature = "wgpu", not(feature = "metal")),
            all(any(target_os = "linux", target_os = "windows"), feature = "wgpu"),
            not(any(target_os = "macos", target_os = "linux", target_os = "windows"))
        ))]
        {
            Self::new("wgpu", Arc::new(acacia_rhi_wgpu::WgpuBackendFactory::new()))
        }
    }

    pub(crate) async fn select_and_open(
        &self,
        surface: Option<SharedSurfaceTarget>,
        requirements: BackendRequirements,
        selection: AdapterSelection,
    ) -> Result<SelectedDevice, GpuError> {
        let mut diagnostics = SelectionDiagnostics::default();
        let mut candidates = Vec::new();

        match self.factory.enumerate_adapters(surface.clone()).await {
            Ok(adapters) => {
                for adapter in adapters {
                    if adapter.backend != self.descriptor.id {
                        diagnostics.attempts.push(SelectionAttempt {
                            backend: self.descriptor.clone(),
                            adapter: Some(adapter.clone()),
                            outcome: SelectionOutcome::BackendIdentityMismatch {
                                reported: adapter.backend,
                            },
                        });
                        continue;
                    }
                    if let Some(outcome) = rejection_reason(&adapter, &requirements, selection) {
                        diagnostics.attempts.push(SelectionAttempt {
                            backend: self.descriptor.clone(),
                            adapter: Some(adapter),
                            outcome,
                        });
                    } else {
                        candidates.push(adapter);
                    }
                }
            }
            Err(error) => diagnostics.attempts.push(SelectionAttempt {
                backend: self.descriptor.clone(),
                adapter: None,
                outcome: SelectionOutcome::EnumerationFailed(error.to_string()),
            }),
        }

        candidates.sort_by(|left, right| compare_candidates(left, right, selection));
        for adapter in candidates {
            let request = AdapterRequest {
                adapter_index: adapter.backend_adapter_index,
                compatible_surface: surface.clone(),
                device: DeviceDescriptor {
                    label: Some("acacia graphics device".to_string()),
                    requirements: requirements.required.clone(),
                    optional_features: requirements.optional_features,
                },
            };
            match self.factory.open_device(request).await {
                Ok(opened) => {
                    diagnostics.attempts.push(SelectionAttempt {
                        backend: self.descriptor.clone(),
                        adapter: Some(opened.adapter.clone()),
                        outcome: SelectionOutcome::Selected,
                    });
                    return Ok(SelectedDevice {
                        backend: self.descriptor.clone(),
                        opened,
                        diagnostics,
                    });
                }
                Err(error) => diagnostics.attempts.push(SelectionAttempt {
                    backend: self.descriptor.clone(),
                    adapter: Some(adapter),
                    outcome: SelectionOutcome::OpenFailed(error.to_string()),
                }),
            }
        }
        Err(GpuError::NoAdapter(SelectionFailure { diagnostics }))
    }
}

/// Return the backend the `metal` and `wgpu` features select for this target.
pub fn linked_backend() -> Result<LinkedBackend, GpuError> {
    BackendProvider::linked().map(|provider| provider.descriptor)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectionOutcome {
    EnumerationFailed(String),
    BackendIdentityMismatch { reported: BackendId },
    RejectedBySoftwarePolicy,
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

fn rejection_reason(
    adapter: &AdapterInfo,
    requirements: &BackendRequirements,
    selection: AdapterSelection,
) -> Option<SelectionOutcome> {
    let is_software = adapter.device_class == DeviceClass::Software;
    let rejected_by_software = match selection.software {
        SoftwareAdapterPolicy::Forbid => is_software,
        SoftwareAdapterPolicy::Require => !is_software,
    };
    if rejected_by_software {
        return Some(SelectionOutcome::RejectedBySoftwarePolicy);
    }
    let selected = requirements
        .required
        .normalized_for_device_request(requirements.optional_features, &adapter.capabilities);
    if !selected.is_satisfied_by(&adapter.capabilities) {
        return Some(SelectionOutcome::MissingRequirements);
    }
    None
}

fn compare_candidates(
    left: &AdapterInfo,
    right: &AdapterInfo,
    selection: AdapterSelection,
) -> Ordering {
    candidate_rank(left, selection)
        .cmp(&candidate_rank(right, selection))
        .then_with(|| left.backend_adapter_index.cmp(&right.backend_adapter_index))
}

fn candidate_rank(adapter: &AdapterInfo, selection: AdapterSelection) -> (u8, u8, u8) {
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
    (power, class, fact_quality)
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
#[path = "tests/selection/mod.rs"]
mod tests;
