use std::{net::SocketAddr, sync::Arc, time::Duration};

use super::FfiJoinTicketValidator;
use super::common::{map_net_error, status_invalid, status_ok, with_net, write_out};
use super::validator::{
    ManagedValidatorLease, register_managed_validator_lease, remove_managed_validator_lease,
};
use crate::{AuthHandler, TransportConfig};

// The caller validates the output pointer before invoking this helper. The
// lease owns callback admission until stop has revoked all outstanding work.
pub(super) unsafe fn start_authority(
    address: SocketAddr,
    host: bool,
    validator: Option<FfiJoinTicketValidator>,
    context: usize,
    output: *mut u64,
    transport: impl FnOnce(Arc<dyn AuthHandler>) -> TransportConfig,
) -> u32 {
    let Some(validator) = validator else {
        return status_invalid("join-ticket validator callback is null");
    };
    if context == 0 {
        return status_invalid("join-ticket validator context is null");
    }
    let lease = Arc::new(ManagedValidatorLease::new(validator, context));
    let lease_id = register_managed_validator_lease(&lease);
    let result = with_net(|net| {
        let transport = transport(lease.clone());
        if host {
            net.start_host_with_and_wait(address, transport, Duration::from_secs(1))
        } else {
            net.start_server_with_and_wait(address, transport, Duration::from_secs(1))
        }
        .map_err(map_net_error)
    });
    match result {
        Ok(()) => {
            // SAFETY: the entry point checked non-null; its caller promises an
            // aligned, exclusively writable u64 output for this call.
            unsafe { write_out(output, lease_id) };
            status_ok()
        }
        Err(code) => {
            lease.revoke();
            let _ = remove_managed_validator_lease(lease_id);
            code
        }
    }
}
