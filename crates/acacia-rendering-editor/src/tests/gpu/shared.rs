use super::*;
use std::sync::{Mutex, Once};

static DEVICES: Mutex<Vec<(GraphicsConfig, GpuDevice)>> = Mutex::new(Vec::new());
static REGISTERED: Once = Once::new();

pub(super) fn get(config: &GraphicsConfig) -> Result<GpuDevice, GpuError> {
    let mut devices = DEVICES
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    acacia_gpu::test_helpers::track_gpu_test_thread();
    if let Some((_, device)) = devices.iter().find(|(key, _)| key == config) {
        return Ok(device.clone());
    }
    let device = open(config)?;
    devices.push((config.clone(), device.clone()));
    REGISTERED.call_once(|| acacia_gpu::test_helpers::register_exit_teardown(release));
    Ok(device)
}

fn release() {
    DEVICES
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clear();
}
