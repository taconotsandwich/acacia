use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};

use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::handle_ids::alloc_handle;

use super::{read, value};
use acacia_audio_bank::AudioBankId;
use acacia_audio_device::AudioBankLease;

static LEASES: OnceLock<Mutex<BTreeMap<u64, AudioBankLease>>> = OnceLock::new();
const MAX_LEASES: usize = 4096;

fn retain(id: u64) -> Result<u64, StatusCode> {
    let mut leases = LEASES
        .get_or_init(Mutex::default)
        .lock()
        .map_err(|_| value::invalid("bank lease registry is unavailable"))?;
    if leases.len() == MAX_LEASES {
        set_last_error("bank lease capacity exhausted");
        return Err(StatusCode::PoolFull);
    }
    let lease = read(|banks| banks.retain(AudioBankId(id)))?;
    let identity = alloc_handle();
    leases.insert(identity, lease);
    Ok(identity)
}

/// Writes a lease identity to `out`. Release it exactly once.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_bank_retain(id: u64, out: Out<'_, u64>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let out = match value::output(out) {
            Ok(out) => out,
            Err(status) => return status,
        };
        value::write(out, retain(id))
    })
}

/// Releasing an owned lease does not require its original runtime world.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_bank_release_lease(identity: u64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let lease = match LEASES.get_or_init(Mutex::default).lock() {
            Ok(mut leases) => leases.remove(&identity),
            Err(_) => return value::invalid("bank lease registry is unavailable"),
        };
        match lease {
            Some(lease) => {
                drop(lease);
                StatusCode::Ok
            }
            None => value::invalid("unknown bank residency lease"),
        }
    })
}
