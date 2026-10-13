use std::{
    fs::OpenOptions,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Instant,
};

use acacia_file_lock::FileLock;

use crate::TestTarget;

pub(super) fn acquire(
    target: TestTarget,
    device: &str,
    bundle: &str,
    canceled: &Arc<AtomicBool>,
    deadline: Instant,
) -> Result<FileLock, String> {
    acquire_in(
        &std::env::temp_dir().join("acacia-test-device-leases"),
        target,
        device,
        bundle,
        canceled,
        deadline,
    )
}

fn acquire_in(
    root: &Path,
    target: TestTarget,
    device: &str,
    bundle: &str,
    canceled: &Arc<AtomicBool>,
    deadline: Instant,
) -> Result<FileLock, String> {
    let platform = match target {
        TestTarget::Android => "android",
        TestTarget::IosSimulator => "ios-simulator",
        _ => return Err("device leases require a mobile target".into()),
    };
    // Encode the complete device identity, so punctuation cannot escape the
    // directory or cause two device IDs to alias after sanitizing them.
    let device_key = device
        .as_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    std::fs::create_dir_all(root).map_err(super::error)?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join(format!("{platform}-{device_key}.lock")))
        .map_err(super::error)?;
    // Keep the persistent lock file in place. Unlinking it while another
    // process waits would let a third caller lock a different inode.
    acacia_process_supervisor::lock_file(
        file,
        &format!("reserve {platform} device {device} for {bundle}"),
        Some(deadline),
        &|| canceled.load(Ordering::Acquire),
    )
    .map_err(super::error)
}

#[cfg(test)]
#[path = "../tests/device/lease/mod.rs"]
mod tests;
