use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use super::common::{call_join_ticket_validator, status_invalid, status_ok};
use super::FfiJoinTicketValidator;

#[cfg(feature = "quic")]
pub(super) struct ManagedValidatorLease {
    callback: Mutex<Option<(FfiJoinTicketValidator, usize)>>,
}

#[cfg(feature = "quic")]
impl ManagedValidatorLease {
    pub(super) fn new(callback: FfiJoinTicketValidator, context: usize) -> Self {
        Self {
            callback: Mutex::new(Some((callback, context))),
        }
    }

    /// Revoke the callback and wait for an in-flight invocation to leave the
    /// critical section. Once this returns, the managed context is no longer
    /// reachable from native code and may be freed.
    pub(super) fn revoke(&self) {
        self.callback
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take();
    }
}

#[cfg(feature = "quic")]
impl crate::AuthHandler for ManagedValidatorLease {
    fn authorize(&self, _addr: SocketAddr, token: &[u8]) -> crate::AuthResult {
        let accepted = {
            let callback = self
                .callback
                .lock()
                .unwrap_or_else(|error| error.into_inner());
            let Some((callback, context)) = *callback else {
                return crate::AuthResult::Reject(crate::RejectReason::new(
                    "join-ticket validator is no longer active",
                ));
            };
            // SAFETY: `FFI_CONTRACT.md` keeps the managed callback and context
            // alive while this lease lock is held, and `token` spans the call.
            unsafe { call_join_ticket_validator(callback, context, token) }
        };
        if accepted == 1 {
            match crate::core::join_ticket::decode_validated_ticket_identity(token) {
                Ok(identity) => crate::AuthResult::Accept(crate::ClientData {
                    join_ticket: Some(identity),
                }),
                Err(_) => {
                    crate::AuthResult::Reject(crate::RejectReason::new("invalid join ticket"))
                }
            }
        } else {
            crate::AuthResult::Reject(crate::RejectReason::new("invalid join ticket"))
        }
    }
}

#[cfg(feature = "quic")]
static NEXT_MANAGED_VALIDATOR_LEASE: AtomicU64 = AtomicU64::new(1);
#[cfg(feature = "quic")]
static MANAGED_VALIDATOR_LEASES: OnceLock<Mutex<HashMap<u64, Weak<ManagedValidatorLease>>>> =
    OnceLock::new();

#[cfg(feature = "quic")]
fn managed_validator_leases() -> &'static Mutex<HashMap<u64, Weak<ManagedValidatorLease>>> {
    MANAGED_VALIDATOR_LEASES.get_or_init(|| Mutex::new(HashMap::new()))
}

#[cfg(feature = "quic")]
pub(super) fn register_managed_validator_lease(lease: &Arc<ManagedValidatorLease>) -> u64 {
    let mut leases = managed_validator_leases()
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    leases.retain(|_, lease| lease.strong_count() != 0);
    loop {
        let id = NEXT_MANAGED_VALIDATOR_LEASE.fetch_add(1, Ordering::Relaxed);
        if id != 0 && !leases.contains_key(&id) {
            leases.insert(id, Arc::downgrade(lease));
            return id;
        }
    }
}

#[cfg(feature = "quic")]
pub(super) fn remove_managed_validator_lease(id: u64) -> Option<Weak<ManagedValidatorLease>> {
    managed_validator_leases()
        .lock()
        .unwrap_or_else(|error| error.into_inner())
        .remove(&id)
}
/// Revoke a managed validator lease after a successful network stop. This
/// synchronizes with any in-flight callback before returning.
#[cfg(feature = "quic")]
#[no_mangle]
pub extern "C" fn acacia_net_managed_validator_revoke_v1(lease_id: u64) -> u32 {
    if lease_id == 0 {
        return status_invalid("managed validator lease is zero");
    }
    let Some(lease) = remove_managed_validator_lease(lease_id) else {
        return status_invalid("managed validator lease is unknown or already revoked");
    };
    if let Some(lease) = lease.upgrade() {
        lease.revoke();
    }
    status_ok()
}
