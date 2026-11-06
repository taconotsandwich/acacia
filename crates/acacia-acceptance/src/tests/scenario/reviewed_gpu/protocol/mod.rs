use super::*;

#[test]
fn publication_never_replaces_an_existing_result() {
    let root = tempfile::tempdir().unwrap();
    let result = root.path().join("result.json");
    std::fs::write(&result, b"retained").unwrap();
    let error = publish_worker_result(&result, &fixture_artifact()).unwrap_err();
    assert!(error.contains("create GPU worker result"), "{error}");
    assert_eq!(std::fs::read(&result).unwrap(), b"retained");
}

#[test]
fn decoder_rejects_noncanonical_and_wrong_case_results() {
    let artifact = fixture_artifact();
    let canonical = serde_json::to_vec(&artifact).unwrap();
    assert_eq!(
        decode(&canonical, GpuWorkerCase::QuadrantReadback).unwrap(),
        artifact
    );

    let mut noncanonical = canonical.clone();
    noncanonical.push(b'\n');
    assert_eq!(
        decode(&noncanonical, GpuWorkerCase::QuadrantReadback).unwrap_err(),
        "GPU worker result is not canonical JSON"
    );
    assert!(
        decode(&canonical, GpuWorkerCase::ResizeIntegrity)
            .unwrap_err()
            .contains("returned QuadrantReadback")
    );
}

#[test]
fn identity_leaves_out_the_adapter_enumeration_index() {
    assert_eq!(identity(0, device(1)), identity(1, device(1)));
}

#[test]
fn identity_tells_apart_physical_devices_of_the_same_model() {
    assert_ne!(identity(0, device(1)), identity(0, device(2)));
}

fn device(seed: u8) -> Option<acacia_gpu::PhysicalDeviceId> {
    Some(acacia_gpu::PhysicalDeviceId::Uuid([seed; 16]))
}

fn identity(
    adapter_backend_index: u32,
    physical_device_id: Option<acacia_gpu::PhysicalDeviceId>,
) -> super::super::GpuIdentityArtifact {
    super::super::GpuIdentityArtifact::from_facts(
        &crate::CapabilityProbeFacts::Gpu {
            backend_id: 1,
            backend_name: "fixture-backend".to_owned(),
            adapter_backend_index,
            adapter_name: "fixture-adapter".to_owned(),
            device_class: acacia_gpu::DeviceClass::Integrated,
            vendor_id: None,
            device_id: None,
            driver: None,
            selection_attempt_count: 1,
        },
        physical_device_id,
    )
    .unwrap()
}

fn fixture_artifact() -> GpuWorkerArtifact {
    GpuWorkerArtifact::new(
        GpuWorkerCase::QuadrantReadback,
        "gpu-device".to_owned(),
        identity(0, device(1)),
        super::super::GpuWorkerResult::QuadrantReadback {
            observation: crate::QuadrantReadbackObservation {
                tight: projection(),
                padded: projection(),
            },
        },
        super::super::GpuTeardownArtifact {
            remaining_texture_count: 0,
            device_lost: false,
            submission_drain_completed: true,
        },
    )
    .unwrap()
}

fn projection() -> crate::Rgba8ReadbackProjection {
    crate::Rgba8ReadbackProjection {
        width: 1,
        height: 1,
        bytes_per_row: 4,
        bytes: vec![1, 2, 3, 4],
    }
}
