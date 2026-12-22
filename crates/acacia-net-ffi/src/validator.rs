use std::net::SocketAddr;
use std::sync::{Arc, Mutex, Weak};

use acacia_ffi_abi::SyncHandleTable;
use acacia_net::engine::decode_validated_ticket_identity;
use acacia_net::{AuthHandler, AuthResult, ClientData, RejectReason};

use super::FfiJoinTicketValidator;
use super::support::{status_invalid, status_ok};

#[cfg(any(feature = "quic", feature = "websocket"))]
pub(super) struct ManagedValidatorLease {
    callback: Mutex<Option<(FfiJoinTicketValidator, usize)>>,
}

#[cfg(any(feature = "quic", feature = "websocket"))]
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
        self.callback.lock().unwrap_or_else(|error| error.into_inner()).take();
    }

    /// Runs the managed validator on `token` while this lease holds it, or
    /// `None` once the lease is revoked.
    fn validate(&self, token: &[u8]) -> Option<u8> {
        let held = self.callback.lock().unwrap_or_else(|error| error.into_inner());
        let (callback, context) = (*held)?;
        let len = i32::try_from(token.len()).unwrap_or(i32::MAX);
        // SAFETY: C# keeps the callback and its managed `context` alive until
        // it revokes this lease, and `revoke` waits for `held`, so both are
        // live for the call; `token` spans at least `len` readable bytes until
        // the callback returns.
        Some(unsafe { callback(context, token.as_ptr(), len) })
    }
}

#[cfg(any(feature = "quic", feature = "websocket"))]
impl AuthHandler for ManagedValidatorLease {
    fn authorize(&self, _addr: SocketAddr, token: &[u8]) -> AuthResult {
        let Some(accepted) = self.validate(token) else {
            return AuthResult::Reject(RejectReason::new("join-ticket validator is no longer active"));
        };
        if accepted == 1 {
            match decode_validated_ticket_identity(token) {
                Ok(identity) => AuthResult::Accept(ClientData {
                    join_ticket: Some(identity),
                }),
                Err(_) => AuthResult::Reject(RejectReason::new("invalid join ticket")),
            }
        } else {
            AuthResult::Reject(RejectReason::new("invalid join ticket"))
        }
    }
}

#[cfg(any(feature = "quic", feature = "websocket"))]
static MANAGED_VALIDATOR_LEASES: SyncHandleTable<Weak<ManagedValidatorLease>> = SyncHandleTable::new();

#[cfg(any(feature = "quic", feature = "websocket"))]
pub(super) fn register_managed_validator_lease(lease: &Arc<ManagedValidatorLease>) -> u64 {
    MANAGED_VALIDATOR_LEASES.with_table_mut(|leases| {
        leases.retain(|lease| lease.strong_count() != 0);
        leases.insert(Arc::downgrade(lease)).unwrap_or(0)
    })
}

#[cfg(any(feature = "quic", feature = "websocket"))]
pub(super) fn remove_managed_validator_lease(id: u64) -> Option<Weak<ManagedValidatorLease>> {
    MANAGED_VALIDATOR_LEASES.remove(id)
}
/// Revoke a managed validator lease after a successful network stop. This
/// synchronizes with any in-flight callback before returning.
#[cfg(any(feature = "quic", feature = "websocket"))]
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_net_managed_validator_revoke(lease_id: u64) -> u32 {
    acacia_ffi_abi::guard_or(
        || acacia_scripting_core::StatusCode::InternalError as u32,
        || {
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
        },
    )
}
