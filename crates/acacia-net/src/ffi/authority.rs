use std::{net::SocketAddr, sync::Arc, time::Duration};

use acacia_scripting_core::abi::Out;

use super::FfiJoinTicketValidator;
use super::support::{map_net_error, status_invalid, status_ok, with_net};
use super::validator::{ManagedValidatorLease, register_managed_validator_lease, remove_managed_validator_lease};
use crate::{AuthHandler, TransportConfig};

// Writes the validator lease id to `output` on success. The lease owns
// callback admission until stop has revoked all outstanding work.
pub(super) fn start_authority(
    address: SocketAddr,
    host: bool,
    validator: Option<FfiJoinTicketValidator>,
    context: usize,
    output: Out<'_, u64>,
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
            output.write(lease_id);
            status_ok()
        }
        Err(code) => {
            lease.revoke();
            let _ = remove_managed_validator_lease(lease_id);
            let _ = super::support::flush_net_events_to_engine_queue();
            code
        }
    }
}
