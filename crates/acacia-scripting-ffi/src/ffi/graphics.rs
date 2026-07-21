use acacia_gpu::{
    AdapterInfo, Fact, FactQuality, GpuDevice, GraphicsCapabilities, GraphicsLimits, LinkedBackend,
    MemoryHeapInfo, QueueInfo, SelectionDiagnostics, SelectionOutcome,
};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access;
use serde::Serialize;

#[derive(Serialize)]
struct GraphicsSnapshot<'a> {
    active_backend: BackendSnapshot<'a>,
    linked_backends: Vec<BackendSnapshot<'a>>,
    adapter: AdapterSnapshot<'a>,
    selection_attempts: Vec<SelectionAttemptSnapshot<'a>>,
}

#[derive(Serialize)]
struct BackendSnapshot<'a> {
    id: u64,
    name: &'a str,
}

#[derive(Serialize)]
struct AdapterSnapshot<'a> {
    backend_id: u64,
    backend_adapter_index: u32,
    name: &'a str,
    vendor_id: Option<u32>,
    device_id: Option<u32>,
    driver: Option<&'a str>,
    device_class: acacia_gpu::DeviceClass,
    address_space: FactSnapshot<acacia_gpu::AddressSpace>,
    power_class: FactSnapshot<acacia_gpu::PowerClass>,
    removable: FactSnapshot<bool>,
    headless: FactSnapshot<bool>,
    queues: Vec<QueueSnapshot>,
    memory_heaps: Vec<MemoryHeapSnapshot>,
    capabilities: CapabilitySnapshot<'a>,
}

#[derive(Serialize)]
struct FactSnapshot<T> {
    quality: FactQuality,
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<T>,
}

#[derive(Serialize)]
struct QueueSnapshot {
    family_index: u32,
    queue_count: u32,
    capability_bits: u8,
}

#[derive(Serialize)]
struct MemoryHeapSnapshot {
    index: u32,
    property_bits: u16,
    budget_bytes: FactSnapshot<u64>,
    used_bytes: FactSnapshot<u64>,
}

#[derive(Serialize)]
struct CapabilitySnapshot<'a> {
    feature_bits: u64,
    limits: &'a GraphicsLimits,
    formats: Vec<TextureFormatSnapshot>,
    timestamp_period_picoseconds: FactSnapshot<u64>,
}

#[derive(Serialize)]
struct TextureFormatSnapshot {
    format_code: u16,
    usage_bits: u32,
    feature_bits: u16,
}

#[derive(Serialize)]
struct SelectionAttemptSnapshot<'a> {
    backend: BackendSnapshot<'a>,
    adapter: Option<AttemptAdapterSnapshot<'a>>,
    outcome: SelectionOutcomeSnapshot<'a>,
}

#[derive(Serialize)]
struct AttemptAdapterSnapshot<'a> {
    backend_id: u64,
    backend_adapter_index: u32,
    name: &'a str,
    device_class: acacia_gpu::DeviceClass,
    address_space: FactSnapshot<acacia_gpu::AddressSpace>,
    power_class: FactSnapshot<acacia_gpu::PowerClass>,
}

#[derive(Serialize)]
struct SelectionOutcomeSnapshot<'a> {
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reported_backend_id: Option<u64>,
}

impl<'a> GraphicsSnapshot<'a> {
    fn new(
        active_backend: &'a LinkedBackend,
        linked_backends: &'a [LinkedBackend],
        adapter: &'a AdapterInfo,
        diagnostics: &'a SelectionDiagnostics,
    ) -> Self {
        Self {
            active_backend: backend_snapshot(active_backend),
            linked_backends: linked_backends.iter().map(backend_snapshot).collect(),
            adapter: adapter_snapshot(adapter),
            selection_attempts: diagnostics
                .attempts
                .iter()
                .map(|attempt| SelectionAttemptSnapshot {
                    backend: backend_snapshot(&attempt.backend),
                    adapter: attempt.adapter.as_ref().map(attempt_adapter_snapshot),
                    outcome: outcome_snapshot(&attempt.outcome),
                })
                .collect(),
        }
    }
}

fn backend_snapshot(backend: &LinkedBackend) -> BackendSnapshot<'_> {
    BackendSnapshot {
        id: backend.id.get(),
        name: &backend.name,
    }
}

fn adapter_snapshot(adapter: &AdapterInfo) -> AdapterSnapshot<'_> {
    AdapterSnapshot {
        backend_id: adapter.backend.get(),
        backend_adapter_index: adapter.backend_adapter_index,
        name: &adapter.name,
        vendor_id: adapter.vendor_id,
        device_id: adapter.device_id,
        driver: adapter.driver.as_deref(),
        device_class: adapter.device_class,
        address_space: fact_snapshot(&adapter.address_space),
        power_class: fact_snapshot(&adapter.power_class),
        removable: fact_snapshot(&adapter.removable),
        headless: fact_snapshot(&adapter.headless),
        queues: adapter.queues.iter().map(queue_snapshot).collect(),
        memory_heaps: adapter
            .memory_heaps
            .iter()
            .map(memory_heap_snapshot)
            .collect(),
        capabilities: capability_snapshot(&adapter.capabilities),
    }
}

fn attempt_adapter_snapshot(adapter: &AdapterInfo) -> AttemptAdapterSnapshot<'_> {
    AttemptAdapterSnapshot {
        backend_id: adapter.backend.get(),
        backend_adapter_index: adapter.backend_adapter_index,
        name: &adapter.name,
        device_class: adapter.device_class,
        address_space: fact_snapshot(&adapter.address_space),
        power_class: fact_snapshot(&adapter.power_class),
    }
}

fn fact_snapshot<T: Copy>(fact: &Fact<T>) -> FactSnapshot<T> {
    FactSnapshot {
        quality: fact.quality(),
        value: fact.value().copied(),
    }
}

fn queue_snapshot(queue: &QueueInfo) -> QueueSnapshot {
    QueueSnapshot {
        family_index: queue.family_index,
        queue_count: queue.queue_count,
        capability_bits: queue.capabilities.bits(),
    }
}

fn memory_heap_snapshot(heap: &MemoryHeapInfo) -> MemoryHeapSnapshot {
    MemoryHeapSnapshot {
        index: heap.index,
        property_bits: heap.properties.bits(),
        budget_bytes: fact_snapshot(&heap.budget_bytes),
        used_bytes: fact_snapshot(&heap.used_bytes),
    }
}

fn capability_snapshot(capabilities: &GraphicsCapabilities) -> CapabilitySnapshot<'_> {
    CapabilitySnapshot {
        feature_bits: capabilities.features.bits(),
        limits: &capabilities.limits,
        formats: capabilities
            .formats
            .iter()
            .map(|format| TextureFormatSnapshot {
                format_code: format.format.stable_code(),
                usage_bits: format.allowed_usages.bits(),
                feature_bits: format.features.bits(),
            })
            .collect(),
        timestamp_period_picoseconds: fact_snapshot(&capabilities.timestamp_period_picoseconds),
    }
}

fn outcome_snapshot(outcome: &SelectionOutcome) -> SelectionOutcomeSnapshot<'_> {
    match outcome {
        SelectionOutcome::EnumerationFailed(detail) => SelectionOutcomeSnapshot {
            kind: "enumeration_failed",
            detail: Some(detail),
            reported_backend_id: None,
        },
        SelectionOutcome::BackendIdentityMismatch { reported } => SelectionOutcomeSnapshot {
            kind: "backend_identity_mismatch",
            detail: None,
            reported_backend_id: Some(reported.get()),
        },
        SelectionOutcome::RejectedBySoftwarePolicy => SelectionOutcomeSnapshot {
            kind: "rejected_by_software_policy",
            detail: None,
            reported_backend_id: None,
        },
        SelectionOutcome::RejectedByAdapterIndex => SelectionOutcomeSnapshot {
            kind: "rejected_by_adapter_index",
            detail: None,
            reported_backend_id: None,
        },
        SelectionOutcome::MissingRequirements => SelectionOutcomeSnapshot {
            kind: "missing_requirements",
            detail: None,
            reported_backend_id: None,
        },
        SelectionOutcome::OpenFailed(detail) => SelectionOutcomeSnapshot {
            kind: "open_failed",
            detail: Some(detail),
            reported_backend_id: None,
        },
        SelectionOutcome::Selected => SelectionOutcomeSnapshot {
            kind: "selected",
            detail: None,
            reported_backend_id: None,
        },
    }
}

fn encode_snapshot(gpu: &GpuDevice) -> Result<Vec<u8>, serde_json::Error> {
    serde_json::to_vec(&GraphicsSnapshot::new(
        gpu.backend(),
        gpu.linked_backends(),
        gpu.adapter_info(),
        gpu.selection_diagnostics(),
    ))
}

fn copy_snapshot(bytes: &[u8], out_buf: *mut u8, buf_len: i32) -> i32 {
    let Ok(required) = i32::try_from(bytes.len()) else {
        set_last_error("graphics snapshot exceeds the FFI size limit");
        return i32::MIN;
    };
    if buf_len < 0 {
        set_last_error("graphics snapshot buffer length cannot be negative");
        return i32::MIN;
    }
    if out_buf.is_null() || buf_len < required {
        return -required;
    }
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, bytes.len());
    }
    required
}

#[no_mangle]
pub extern "C" fn acacia_graphics_snapshot(out_buf: *mut u8, buf_len: i32) -> i32 {
    match access::read_resource::<GpuDevice, _>(|gpu| encode_snapshot(gpu)) {
        Ok(Ok(bytes)) => copy_snapshot(&bytes, out_buf, buf_len),
        Ok(Err(error)) => {
            set_last_error(&format!("failed to encode graphics snapshot: {error}"));
            i32::MIN
        }
        Err(_) => {
            set_last_error("graphics device is unavailable");
            i32::MIN
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_gpu::{AddressSpace, PowerClass};

    #[test]
    fn unavailable_fact_has_no_fabricated_value() {
        let snapshot = fact_snapshot(&Fact::<AddressSpace>::unavailable());
        assert_eq!(snapshot.quality, FactQuality::Unavailable);
        assert_eq!(snapshot.value, None);
    }

    #[test]
    fn independent_topology_facts_keep_their_quality() {
        let address = fact_snapshot(&Fact::exact(AddressSpace::Unified));
        let power = fact_snapshot(&Fact::inferred(PowerClass::Variable));
        assert_eq!(address.quality, FactQuality::Exact);
        assert_eq!(address.value, Some(AddressSpace::Unified));
        assert_eq!(power.quality, FactQuality::Inferred);
        assert_eq!(power.value, Some(PowerClass::Variable));
    }

    #[test]
    fn snapshot_copy_uses_two_call_buffer_contract() {
        let bytes = br#"{"active_backend":{"id":1,"name":"metal"}}"#;
        let required = i32::try_from(bytes.len()).unwrap();
        assert_eq!(copy_snapshot(bytes, std::ptr::null_mut(), 0), -required);
        let mut output = vec![0_u8; bytes.len()];
        assert_eq!(
            copy_snapshot(bytes, output.as_mut_ptr(), required - 1),
            -required
        );
        assert_eq!(
            copy_snapshot(bytes, output.as_mut_ptr(), required),
            required
        );
        assert_eq!(output, bytes);
    }
}
