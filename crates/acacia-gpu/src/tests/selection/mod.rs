use std::sync::Arc;

use acacia_rhi::{
    AdapterInfo, AdapterRequest, AddressSpace, BackendId, DeviceClass, Fact, GraphicsCapabilities,
    GraphicsFeatures, GraphicsLimitRequirements, GraphicsLimits, OpenedDevice, PowerClass,
    RhiBackendFactory, RhiError, RhiFuture, RhiResult, SharedSurfaceTarget, SoftwareAdapterPolicy,
};

use super::*;

#[derive(Clone)]
struct FailingFactory {
    id: BackendId,
    adapters: Vec<AdapterInfo>,
    enumeration_error: Option<&'static str>,
    open_error: &'static str,
}

impl RhiBackendFactory for FailingFactory {
    fn backend_id(&self) -> BackendId {
        self.id
    }

    fn enumerate_adapters(
        &self,
        _compatible_surface: Option<SharedSurfaceTarget>,
    ) -> RhiFuture<'_, RhiResult<Vec<AdapterInfo>>> {
        Box::pin(async move {
            if let Some(reason) = self.enumeration_error {
                return Err(RhiError::Backend {
                    backend: self.id,
                    code: "enumeration".to_string(),
                    message: reason.to_string(),
                });
            }
            Ok(self.adapters.clone())
        })
    }

    fn open_device(&self, _request: AdapterRequest) -> RhiFuture<'_, RhiResult<OpenedDevice>> {
        Box::pin(async move {
            Err(RhiError::DeviceRequestRejected {
                backend: self.id,
                reason: self.open_error.to_string(),
            })
        })
    }
}

fn backend_id(value: u64) -> BackendId {
    BackendId::new(value).expect("test backend ID is nonzero")
}

fn adapter(backend: BackendId, index: u32, name: &str, class: DeviceClass) -> AdapterInfo {
    AdapterInfo {
        backend,
        backend_adapter_index: index,
        name: name.to_string(),
        vendor_id: None,
        device_id: None,
        driver: None,
        physical_device_id: None,
        device_class: class,
        address_space: Fact::exact(AddressSpace::Unknown),
        power_class: Fact::unavailable(),
        removable: Fact::unavailable(),
        headless: Fact::unavailable(),
        queues: Vec::new(),
        memory_heaps: Vec::new(),
        capabilities: GraphicsCapabilities {
            features: GraphicsFeatures::empty(),
            limits: GraphicsLimits::default(),
            formats: Vec::new(),
            timestamp_period_picoseconds: Fact::unavailable(),
        },
    }
}

fn provider(name: &str, id: BackendId, adapters: Vec<AdapterInfo>) -> BackendProvider {
    BackendProvider::new(
        name,
        Arc::new(FailingFactory {
            id,
            adapters,
            enumeration_error: None,
            open_error: "test open failure",
        }),
    )
    .expect("test registration is valid")
}

fn expect_selection_error(result: Result<SelectedDevice, GpuError>) -> GpuError {
    match result {
        Err(error) => error,
        Ok(_) => panic!("expected adapter selection to fail"),
    }
}

#[test]
fn selection_failure_preserves_rejection_reasons() {
    let id = backend_id(1);
    let backend = provider(
        "test",
        id,
        vec![
            adapter(id, 3, "hardware adapter", DeviceClass::Integrated),
            adapter(id, 9, "software adapter", DeviceClass::Software),
        ],
    );
    let selection = AdapterSelection {
        software: SoftwareAdapterPolicy::Require,
        ..AdapterSelection::default()
    };

    let error = expect_selection_error(pollster::block_on(backend.select_and_open(
        None,
        BackendRequirements::default(),
        selection,
    )));
    let GpuError::NoAdapter(failure) = error else {
        panic!("expected adapter selection failure");
    };
    assert_eq!(failure.diagnostics.attempts.len(), 2);
    assert_eq!(
        failure.diagnostics.attempts[0].outcome,
        SelectionOutcome::RejectedBySoftwarePolicy
    );
    assert!(matches!(
        failure.diagnostics.attempts[1].outcome,
        SelectionOutcome::OpenFailed(_)
    ));
    let message = failure.to_string();
    assert!(message.contains("test[3] 'hardware adapter'"));
    assert!(message.contains("test[9] 'software adapter'"));
}

#[test]
fn a_factory_cannot_report_another_backends_adapter() {
    let registered_id = backend_id(1);
    let reported_id = backend_id(2);
    let backend = provider(
        "mismatch",
        registered_id,
        vec![adapter(
            reported_id,
            0,
            "wrong backend",
            DeviceClass::Discrete,
        )],
    );

    let error = expect_selection_error(pollster::block_on(backend.select_and_open(
        None,
        BackendRequirements::default(),
        AdapterSelection::default(),
    )));
    let GpuError::NoAdapter(failure) = error else {
        panic!("expected adapter selection failure");
    };
    assert_eq!(
        failure.diagnostics.attempts[0].outcome,
        SelectionOutcome::BackendIdentityMismatch {
            reported: reported_id
        }
    );
}

#[test]
fn viable_open_failures_fall_through_in_rank_order() {
    let id = backend_id(1);
    let backend = provider(
        "test",
        id,
        vec![
            adapter(id, 0, "integrated", DeviceClass::Integrated),
            adapter(id, 1, "discrete", DeviceClass::Discrete),
        ],
    );

    let error = expect_selection_error(pollster::block_on(backend.select_and_open(
        None,
        BackendRequirements::default(),
        AdapterSelection::default(),
    )));
    let GpuError::NoAdapter(failure) = error else {
        panic!("expected adapter selection failure");
    };
    let attempts = &failure.diagnostics.attempts;
    assert_eq!(attempts.len(), 2);
    assert_eq!(attempts[0].adapter.as_ref().unwrap().name, "discrete");
    assert_eq!(attempts[1].adapter.as_ref().unwrap().name, "integrated");
    assert!(
        attempts
            .iter()
            .all(|attempt| matches!(attempt.outcome, SelectionOutcome::OpenFailed(_)))
    );
}

#[test]
fn allowing_software_tries_hardware_first_and_software_after() {
    let id = backend_id(1);
    let backend = provider(
        "test",
        id,
        vec![
            adapter(id, 0, "software", DeviceClass::Software),
            adapter(id, 1, "integrated", DeviceClass::Integrated),
        ],
    );
    let selection = AdapterSelection {
        software: SoftwareAdapterPolicy::Allow,
        ..AdapterSelection::default()
    };

    let error = expect_selection_error(pollster::block_on(backend.select_and_open(
        None,
        BackendRequirements::default(),
        selection,
    )));
    let GpuError::NoAdapter(failure) = error else {
        panic!("expected adapter selection failure");
    };
    let attempts = &failure.diagnostics.attempts;
    assert_eq!(attempts.len(), 2);
    assert_eq!(attempts[0].adapter.as_ref().unwrap().name, "integrated");
    assert_eq!(attempts[1].adapter.as_ref().unwrap().name, "software");
    assert!(
        attempts
            .iter()
            .all(|attempt| matches!(attempt.outcome, SelectionOutcome::OpenFailed(_)))
    );
}

#[test]
fn performance_and_efficiency_preferences_rank_device_class_independently() {
    let id = backend_id(1);
    let integrated = adapter(id, 0, "integrated", DeviceClass::Integrated);
    let discrete = adapter(id, 1, "discrete", DeviceClass::Discrete);
    let performance = AdapterSelection {
        preference: DevicePreference::Performance,
        ..AdapterSelection::default()
    };
    let efficiency = AdapterSelection {
        preference: DevicePreference::Efficiency,
        ..AdapterSelection::default()
    };
    assert!(candidate_rank(&discrete, performance) < candidate_rank(&integrated, performance));
    assert!(candidate_rank(&integrated, efficiency) < candidate_rank(&discrete, efficiency));

    let mut external_unified = adapter(id, 2, "external", DeviceClass::External);
    external_unified.address_space = Fact::exact(AddressSpace::Unified);
    external_unified.power_class = Fact::inferred(PowerClass::Variable);
    assert_eq!(external_unified.device_class, DeviceClass::External);
    assert_eq!(
        external_unified.address_space.value(),
        Some(&AddressSpace::Unified)
    );
}

#[test]
fn optional_features_are_selected_before_requirement_prefiltering() {
    let id = backend_id(1);
    let mut candidate = adapter(id, 0, "adapter", DeviceClass::Integrated);
    candidate.capabilities.features =
        GraphicsFeatures::IMMEDIATE_DATA | GraphicsFeatures::MULTIVIEW;
    candidate.capabilities.limits.max_immediate_data_size = 4;
    candidate.capabilities.limits.max_multiview_view_count = 2;
    let requirements = BackendRequirements {
        required: GraphicsRequirements {
            limits: GraphicsLimitRequirements {
                max_immediate_data_size: 4,
                max_multiview_view_count: 2,
                ..GraphicsLimitRequirements::default()
            },
            ..GraphicsRequirements::default()
        },
        optional_features: GraphicsFeatures::IMMEDIATE_DATA | GraphicsFeatures::MULTIVIEW,
    };

    assert_eq!(
        rejection_reason(&candidate, &requirements, AdapterSelection::default()),
        None
    );
}

#[test]
fn the_default_backend_is_native_unless_the_wgpu_feature_swaps_it_in() {
    let expected = if cfg!(any(
        feature = "wgpu",
        not(any(
            target_os = "macos",
            target_os = "linux",
            target_os = "windows"
        ))
    )) {
        GraphicsBackendPreference::Wgpu
    } else {
        GraphicsBackendPreference::Native
    };
    assert_eq!(GraphicsConfig::default().backend, expected);
}

// The native backend is linked on every desktop target, whichever wgpu
// feature is on, so asking for it never lands on wgpu.
#[cfg(any(target_os = "macos", target_os = "linux", target_os = "windows"))]
#[test]
fn native_preference_selects_the_target_backend() {
    let expected = if cfg!(target_os = "macos") {
        "metal"
    } else {
        "ash"
    };
    let backend = linked_backend(GraphicsBackendPreference::Native).unwrap();
    assert_eq!(backend.name, expected);
}

#[cfg(any(
    feature = "wgpu-alternative",
    not(any(target_os = "macos", target_os = "linux", target_os = "windows"))
))]
#[test]
fn wgpu_preference_selects_wgpu_where_it_is_linked() {
    let backend = linked_backend(GraphicsBackendPreference::Wgpu).unwrap();
    assert_eq!(backend.name, "wgpu");
}

#[cfg(all(
    any(target_os = "macos", target_os = "linux", target_os = "windows"),
    not(feature = "wgpu-alternative")
))]
#[test]
fn an_unlinked_backend_is_an_error_rather_than_a_fallback() {
    let error = linked_backend(GraphicsBackendPreference::Wgpu).unwrap_err();
    assert!(matches!(
        error,
        GpuError::UnlinkedBackend(GraphicsBackendPreference::Wgpu)
    ));
    assert_eq!(
        error.to_string(),
        "graphics backend 'wgpu' is not linked into this build"
    );
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
#[test]
fn native_preference_is_an_error_where_the_target_has_no_native_backend() {
    let error = linked_backend(GraphicsBackendPreference::Native).unwrap_err();
    assert!(matches!(
        error,
        GpuError::UnlinkedBackend(GraphicsBackendPreference::Native)
    ));
}

#[cfg(all(
    any(target_os = "macos", target_os = "linux", target_os = "windows"),
    not(feature = "wgpu-alternative")
))]
#[test]
fn a_device_for_an_unlinked_backend_fails_before_any_adapter_is_tried() {
    let config = GraphicsConfig {
        backend: GraphicsBackendPreference::Wgpu,
        ..GraphicsConfig::default()
    };
    let Err(error) = crate::GpuDevice::new_with_config(&config) else {
        panic!("an unlinked backend must not open a device");
    };
    assert!(matches!(
        error,
        GpuError::UnlinkedBackend(GraphicsBackendPreference::Wgpu)
    ));
}
