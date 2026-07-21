use std::sync::Arc;

use acacia_rhi::{
    AdapterInfo, AdapterRequest, AddressSpace, BackendId, DeviceClass, Fact, GraphicsCapabilities,
    GraphicsFeatures, GraphicsLimits, OpenedDevice, PowerClass, RhiBackendFactory, RhiError,
    RhiFuture, RhiResult, SharedSurfaceTarget,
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

fn registration(name: &str, id: BackendId, adapters: Vec<AdapterInfo>) -> BackendRegistration {
    BackendRegistration::new(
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
fn duplicate_names_and_ids_are_rejected() {
    let first_id = backend_id(1);
    let mut registry = BackendRegistry::new();
    registry
        .register(registration("first", first_id, Vec::new()))
        .expect("first registration succeeds");
    assert!(registry
        .register(registration("first", backend_id(2), Vec::new()))
        .is_err());
    assert!(registry
        .register(registration("second", first_id, Vec::new()))
        .is_err());
}

#[test]
fn named_selection_enumerates_only_that_linked_backend() {
    let first_id = backend_id(1);
    let second_id = backend_id(2);
    let mut registry = BackendRegistry::new();
    registry
        .register(registration("first", first_id, Vec::new()))
        .unwrap();
    registry
        .register(registration("second", second_id, Vec::new()))
        .unwrap();

    let selected = registry
        .selected_registrations(&StartupBackend::Named("second".to_string()))
        .expect("named backend is linked");
    assert_eq!(selected.len(), 1);
    assert_eq!(selected[0].descriptor.name, "second");
    assert!(registry
        .selected_registrations(&StartupBackend::Named("missing".to_string()))
        .is_err());
}

#[test]
fn selection_failure_preserves_rejection_reasons() {
    let hardware_id = backend_id(1);
    let software_id = backend_id(2);
    let mut registry = BackendRegistry::new();
    registry
        .register(registration(
            "hardware",
            hardware_id,
            vec![adapter(
                hardware_id,
                3,
                "hardware adapter",
                DeviceClass::Integrated,
            )],
        ))
        .unwrap();
    registry
        .register(registration(
            "software",
            software_id,
            vec![adapter(
                software_id,
                9,
                "software adapter",
                DeviceClass::Software,
            )],
        ))
        .unwrap();
    let selection = GraphicsSelection {
        startup: StartupBackend::Auto,
        adapter: AdapterSelection {
            forced_adapter_index: Some(9),
            ..AdapterSelection::default()
        },
    };

    let error = expect_selection_error(pollster::block_on(registry.select_and_open(
        None,
        BackendRequirements::default(),
        &selection,
    )));
    let GpuError::NoAdapter(failure) = error else {
        panic!("expected adapter selection failure");
    };
    assert_eq!(failure.diagnostics.attempts.len(), 2);
    assert_eq!(
        failure.diagnostics.attempts[0].outcome,
        SelectionOutcome::RejectedByAdapterIndex
    );
    assert_eq!(
        failure.diagnostics.attempts[1].outcome,
        SelectionOutcome::RejectedBySoftwarePolicy
    );
    let message = failure.to_string();
    assert!(message.contains("hardware[3] 'hardware adapter'"));
    assert!(message.contains("software[9] 'software adapter'"));
}

#[test]
fn a_factory_cannot_report_another_backends_adapter() {
    let registered_id = backend_id(1);
    let reported_id = backend_id(2);
    let mut registry = BackendRegistry::new();
    registry
        .register(registration(
            "mismatch",
            registered_id,
            vec![adapter(
                reported_id,
                0,
                "wrong backend",
                DeviceClass::Discrete,
            )],
        ))
        .unwrap();

    let error = expect_selection_error(pollster::block_on(registry.select_and_open(
        None,
        BackendRequirements::default(),
        &GraphicsSelection::default(),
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
    let integrated_id = backend_id(1);
    let discrete_id = backend_id(2);
    let mut registry = BackendRegistry::new();
    registry
        .register(registration(
            "integrated",
            integrated_id,
            vec![adapter(
                integrated_id,
                0,
                "integrated",
                DeviceClass::Integrated,
            )],
        ))
        .unwrap();
    registry
        .register(registration(
            "discrete",
            discrete_id,
            vec![adapter(discrete_id, 0, "discrete", DeviceClass::Discrete)],
        ))
        .unwrap();

    let error = expect_selection_error(pollster::block_on(registry.select_and_open(
        None,
        BackendRequirements::default(),
        &GraphicsSelection::default(),
    )));
    let GpuError::NoAdapter(failure) = error else {
        panic!("expected adapter selection failure");
    };
    let attempts = &failure.diagnostics.attempts;
    assert_eq!(attempts.len(), 2);
    assert_eq!(attempts[0].backend.name, "discrete");
    assert_eq!(attempts[1].backend.name, "integrated");
    assert!(attempts
        .iter()
        .all(|attempt| matches!(attempt.outcome, SelectionOutcome::OpenFailed(_))));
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
