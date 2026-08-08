#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone)]
struct SharedCoreClrHostState {
    host: &'static acacia_script_cs::hosting::bridge::CoreClrHost,
    engine_dll: Option<std::path::PathBuf>,
}

#[cfg(not(target_arch = "wasm32"))]
static SHARED_CORECLR_HOST: std::sync::Mutex<Option<SharedCoreClrHostState>> =
    std::sync::Mutex::new(None);

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct CoreClrPlayOwner {
    session_id: u64,
    schedule_thread: std::thread::ThreadId,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
struct CoreClrPlayOwnershipState {
    active: Option<CoreClrPlayOwner>,
    next_session_id: u64,
}

#[cfg(not(target_arch = "wasm32"))]
impl CoreClrPlayOwnershipState {
    fn claim(
        &mut self,
        schedule_thread: std::thread::ThreadId,
    ) -> Result<CoreClrPlayOwner, String> {
        if let Some(owner) = self.active {
            if owner.schedule_thread != schedule_thread {
                return Err(format!(
                    "cannot set up managed play: CoreCLR managed play is owned by schedule thread {:?}, not {:?}",
                    owner.schedule_thread, schedule_thread
                ));
            }
            return Err(format!(
                "a CoreCLR managed play session is already active on schedule thread {:?}",
                owner.schedule_thread
            ));
        }
        self.next_session_id = self.next_session_id.wrapping_add(1);
        if self.next_session_id == 0 {
            self.next_session_id = 1;
        }
        let owner = CoreClrPlayOwner {
            session_id: self.next_session_id,
            schedule_thread,
        };
        self.active = Some(owner);
        Ok(owner)
    }

    fn validate(
        &self,
        owner: CoreClrPlayOwner,
        schedule_thread: std::thread::ThreadId,
        operation: &str,
    ) -> Result<(), String> {
        let Some(active) = self.active else {
            return Err(format!(
                "cannot {operation}: the CoreCLR managed play session is no longer active"
            ));
        };
        if active.session_id != owner.session_id {
            return Err(format!(
                "cannot {operation}: another CoreCLR managed play session owns the process"
            ));
        }
        if active.schedule_thread != schedule_thread {
            return Err(format!(
                "cannot {operation}: CoreCLR managed play is owned by schedule thread {:?}, not {:?}",
                active.schedule_thread, schedule_thread
            ));
        }
        Ok(())
    }

    fn release(&mut self, owner: CoreClrPlayOwner) {
        if self
            .active
            .is_some_and(|active| active.session_id == owner.session_id)
        {
            self.active = None;
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
type CoreClrPlayOwnership = std::sync::Mutex<CoreClrPlayOwnershipState>;

#[cfg(not(target_arch = "wasm32"))]
static CORECLR_PLAY_OWNERSHIP: CoreClrPlayOwnership =
    std::sync::Mutex::new(CoreClrPlayOwnershipState {
        active: None,
        next_session_id: 0,
    });

#[cfg(not(target_arch = "wasm32"))]
struct CoreClrPlayLeaseInner {
    owner: CoreClrPlayOwner,
    ownership: &'static CoreClrPlayOwnership,
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for CoreClrPlayLeaseInner {
    fn drop(&mut self) {
        self.ownership
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .release(self.owner);
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone)]
pub(crate) struct CoreClrPlayLease {
    inner: std::sync::Arc<CoreClrPlayLeaseInner>,
}

#[cfg(not(target_arch = "wasm32"))]
impl CoreClrPlayLease {
    pub(crate) fn validate(&self, operation: &str) -> Result<(), String> {
        let ownership = self
            .inner
            .ownership
            .lock()
            .map_err(|_| "CoreCLR managed play ownership is poisoned".to_string())?;
        ownership.validate(self.inner.owner, std::thread::current().id(), operation)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn claim_coreclr_play_session_from(
    ownership: &'static CoreClrPlayOwnership,
) -> Result<CoreClrPlayLease, String> {
    let owner = ownership
        .lock()
        .map_err(|_| "CoreCLR managed play ownership is poisoned".to_string())?
        .claim(std::thread::current().id())?;
    Ok(CoreClrPlayLease {
        inner: std::sync::Arc::new(CoreClrPlayLeaseInner { owner, ownership }),
    })
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn claim_coreclr_play_session() -> Result<CoreClrPlayLease, String> {
    claim_coreclr_play_session_from(&CORECLR_PLAY_OWNERSHIP)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn shared_coreclr_host(
    runtime_config: &std::path::Path,
    host_kind: acacia_script_cs::hosting::abi::ManagedHostKind,
) -> Result<
    &'static acacia_script_cs::hosting::bridge::CoreClrHost,
    acacia_script_cs::hosting::runtime::ScriptingError,
> {
    shared_coreclr_host_from(runtime_config, host_kind, || {
        acacia_script_cs::hosting::bridge::CoreClrHost::init(runtime_config, host_kind)
    })
}

#[cfg(not(target_arch = "wasm32"))]
pub fn shared_coreclr_host_with_hostfxr(
    runtime_config: &std::path::Path,
    hostfxr_path: &std::path::Path,
    host_kind: acacia_script_cs::hosting::abi::ManagedHostKind,
) -> Result<
    &'static acacia_script_cs::hosting::bridge::CoreClrHost,
    acacia_script_cs::hosting::runtime::ScriptingError,
> {
    shared_coreclr_host_from(runtime_config, host_kind, || {
        acacia_script_cs::hosting::bridge::CoreClrHost::init_with_hostfxr(
            runtime_config,
            hostfxr_path,
            host_kind,
        )
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn shared_coreclr_host_from(
    runtime_config: &std::path::Path,
    host_kind: acacia_script_cs::hosting::abi::ManagedHostKind,
    initialize: impl FnOnce() -> Result<
        acacia_script_cs::hosting::bridge::CoreClrHost,
        acacia_script_cs::hosting::runtime::ScriptingError,
    >,
) -> Result<
    &'static acacia_script_cs::hosting::bridge::CoreClrHost,
    acacia_script_cs::hosting::runtime::ScriptingError,
> {
    let mut state = SHARED_CORECLR_HOST.lock().map_err(|_| {
        acacia_script_cs::hosting::runtime::ScriptingError::ManagedLoadFailed(
            "CoreCLR host slot is poisoned".to_string(),
        )
    })?;
    if let Some(state) = state.as_ref() {
        // CoreCLR starts once per process, so the flavor the first caller
        // advertised is the one every later caller has to live with.
        if state.host.host_kind() != host_kind {
            return Err(
                acacia_script_cs::hosting::runtime::ScriptingError::ManagedLoadFailed(format!(
                    "the shared CoreCLR host was started as {:?} and cannot be reused as {host_kind:?}",
                    state.host.host_kind()
                )),
            );
        }
        return Ok(state.host);
    }

    let initialized = initialize()?;
    let initialized = Box::leak(Box::new(initialized));
    *state = Some(SharedCoreClrHostState {
        host: initialized,
        engine_dll: coreclr_owner_engine_dll(runtime_config),
    });
    Ok(initialized)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn shared_coreclr_engine_bridge_dll(
    requested_engine_dll: &std::path::Path,
) -> Result<std::path::PathBuf, acacia_script_cs::hosting::runtime::ScriptingError> {
    let state = SHARED_CORECLR_HOST.lock().map_err(|_| {
        acacia_script_cs::hosting::runtime::ScriptingError::ManagedLoadFailed(
            "CoreCLR host slot is poisoned".to_string(),
        )
    })?;
    let owner_engine_dll = state.as_ref().and_then(|state| state.engine_dll.as_deref());
    resolve_engine_bridge_dll(owner_engine_dll, requested_engine_dll)
}

#[cfg(not(target_arch = "wasm32"))]
fn coreclr_owner_engine_dll(runtime_config: &std::path::Path) -> Option<std::path::PathBuf> {
    runtime_config
        .parent()
        .map(|dir| dir.join("Acacia.Engine.dll"))
        .filter(|path| path.is_file())
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn resolve_engine_bridge_dll(
    owner_engine_dll: Option<&std::path::Path>,
    requested_engine_dll: &std::path::Path,
) -> Result<std::path::PathBuf, acacia_script_cs::hosting::runtime::ScriptingError> {
    match owner_engine_dll {
        Some(path) if path.is_file() => Ok(path.to_path_buf()),
        Some(path) => Err(
            acacia_script_cs::hosting::runtime::ScriptingError::AssemblyNotFound(
                path.display().to_string(),
            ),
        ),
        None => Ok(requested_engine_dll.to_path_buf()),
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    fn ownership() -> &'static CoreClrPlayOwnership {
        Box::leak(Box::new(std::sync::Mutex::new(
            CoreClrPlayOwnershipState::default(),
        )))
    }

    #[test]
    fn managed_play_lease_rejects_a_second_session_until_release() {
        let ownership = ownership();
        let first = claim_coreclr_play_session_from(ownership).expect("first play session");
        let second = match claim_coreclr_play_session_from(ownership) {
            Ok(_) => panic!("second play session must be rejected"),
            Err(error) => error,
        };
        assert!(second.contains("already active"));

        drop(first);
        let replacement =
            claim_coreclr_play_session_from(ownership).expect("replacement play session");
        replacement.validate("reload managed play").unwrap();
    }

    #[test]
    fn managed_play_lease_rejects_wrong_schedule_thread() {
        let ownership = ownership();
        let lease = claim_coreclr_play_session_from(ownership).expect("play session");
        let error = std::thread::scope(|scope| {
            scope
                .spawn(|| lease.validate("reload managed play"))
                .join()
                .expect("wrong-thread validation")
                .expect_err("wrong schedule thread must be rejected")
        });
        assert!(error.contains("owned by schedule thread"));
        lease.validate("reload managed play").unwrap();

        let setup_error = std::thread::scope(|scope| {
            scope
                .spawn(|| match claim_coreclr_play_session_from(ownership) {
                    Ok(_) => panic!("wrong-thread setup must be rejected"),
                    Err(error) => error,
                })
                .join()
                .expect("wrong-thread setup validation")
        });
        assert!(setup_error.contains("cannot set up managed play"));
    }

    #[test]
    fn managed_play_lease_rolls_back_when_setup_panics() {
        let ownership = ownership();
        let setup = std::panic::catch_unwind(|| {
            let _lease = claim_coreclr_play_session_from(ownership).expect("play session");
            panic!("setup failed");
        });
        assert!(setup.is_err());

        claim_coreclr_play_session_from(ownership).expect("retry after setup panic");
    }

    #[test]
    fn managed_play_setup_cleanup_guard_delays_rollback_until_cleanup_finishes() {
        let ownership = ownership();
        let resource_lease = claim_coreclr_play_session_from(ownership).expect("play session");
        let setup_cleanup_guard = resource_lease.clone();
        drop(resource_lease);

        assert!(claim_coreclr_play_session_from(ownership).is_err());
        drop(setup_cleanup_guard);
        claim_coreclr_play_session_from(ownership).expect("retry after setup cleanup");
    }
}
