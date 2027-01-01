use acacia_audio_bank::AudioBanksInternal as _;
use acacia_audio_core::engine::RawId as _;
use acacia_ffi_abi::{Out, SyncHandleTable};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;

use super::{read, value};
use acacia_audio_bank::AudioBank;
use acacia_audio_device::AudioBankLease;

static LEASES: SyncHandleTable<AudioBankLease> = SyncHandleTable::new();
const MAX_LEASES: usize = 4096;

fn retain(id: u64) -> Result<u64, StatusCode> {
    if LEASES.len() >= MAX_LEASES {
        set_last_error("bank lease capacity exhausted");
        return Err(StatusCode::PoolFull);
    }
    let lease = read(|banks| banks.retain(AudioBank::from_raw(id)))?;
    LEASES.with_table_mut(|leases| {
        if leases.len() >= MAX_LEASES {
            set_last_error("bank lease capacity exhausted");
            return Err(StatusCode::PoolFull);
        }
        leases.insert(lease).ok_or_else(|| {
            set_last_error("bank lease capacity exhausted");
            StatusCode::PoolFull
        })
    })
}

/// Writes a lease identity to `out`. Release it exactly once.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_audio_bank_retain(id: u64, out: Out<'_, u64>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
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
    acacia_ffi_abi::guard(|| match LEASES.remove(identity) {
        Some(lease) => {
            drop(lease);
            StatusCode::Ok
        }
        None => value::invalid("unknown bank residency lease"),
    })
}
