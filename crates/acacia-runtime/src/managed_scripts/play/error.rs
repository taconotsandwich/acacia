/// Error validating ownership of a managed C# play session.
#[derive(Debug, thiserror::Error)]
pub enum ManagedPlayOwnerError {
    #[error("world does not own a managed play session")]
    NoSessionOwned,
    #[error("world owns a stale managed play session")]
    StaleSession,
    #[cfg(not(target_arch = "wasm32"))]
    #[error("no owned CoreCLR managed play session is loaded")]
    NoCoreClrLease,
    #[cfg(not(target_arch = "wasm32"))]
    #[error("CoreCLR managed play ownership is poisoned")]
    CoreClrOwnershipPoisoned,
    #[cfg(not(target_arch = "wasm32"))]
    #[error("cannot {operation}: the CoreCLR managed play session is no longer active")]
    CoreClrSessionInactive { operation: &'static str },
    #[cfg(not(target_arch = "wasm32"))]
    #[error("cannot {operation}: another CoreCLR managed play session owns the process")]
    CoreClrSessionOwnedByAnother { operation: &'static str },
    #[cfg(not(target_arch = "wasm32"))]
    #[error("cannot {operation}: CoreCLR managed play is owned by schedule thread {owner:?}, not {current:?}")]
    WrongThread {
        operation: &'static str,
        owner: std::thread::ThreadId,
        current: std::thread::ThreadId,
    },
    #[error("managed play owner changed during shutdown")]
    OwnerChangedDuringShutdown,
}

/// Error validating or detaching managed scripts during teardown or reload.
#[derive(Debug, thiserror::Error)]
pub enum ManagedScriptDetachError {
    #[error("managed play teardown cannot reenter active dispatch {serial}")]
    ActiveDispatchReentry { serial: u64 },
    #[error("{0}")]
    BeginTeardown(&'static str),
    #[error("{0}")]
    DispatchScope(&'static str),
    #[error("duplicate managed script detach entity={entity_bits:#x} type={script_type_id:#x}")]
    DuplicateScript { entity_bits: u64, script_type_id: u64 },
    #[error("managed script detach entity identity changed for entity={entity_bits:#x} type={script_type_id:#x}")]
    EntityIdentityChanged { entity_bits: u64, script_type_id: u64 },
    #[error("managed script detach entity is dead entity={entity_bits:#x} type={script_type_id:#x}")]
    EntityDead { entity_bits: u64, script_type_id: u64 },
    #[error("no managed script type registry is loaded")]
    MissingScriptTypeRegistry,
    #[cfg(not(target_arch = "wasm32"))]
    #[error("registered script type {script_type_id:#x} has no canonical name")]
    MissingScriptTypeName { script_type_id: u64 },
    #[error("live managed script type {script_type_id:#x} is not registered")]
    UnregisteredScriptType { script_type_id: u64 },
    #[error("managed script disappeared before detach entity={entity_bits:#x} type={script_type_id:#x}")]
    DisappearedBeforeDetach { entity_bits: u64, script_type_id: u64 },
    #[error("managed script slot entity mismatch before detach entity={entity_bits:#x} type={script_type_id:#x}")]
    SlotEntityMismatch { entity_bits: u64, script_type_id: u64 },
    #[error("managed script is no longer live before detach entity={entity_bits:#x} type={script_type_id:#x}")]
    NoLongerLive { entity_bits: u64, script_type_id: u64 },
    #[error(
        "managed script attachment identity changed before detach entity={entity_bits:#x} type={script_type_id:#x}"
    )]
    AttachmentIdentityChanged { entity_bits: u64, script_type_id: u64 },
    #[error("managed script placeholder became live before cleanup entity={entity_bits:#x} type={script_type_id:#x}")]
    PlaceholderBecameLive { entity_bits: u64, script_type_id: u64 },
    #[error(
        "managed script placeholder identity changed before cleanup entity={entity_bits:#x} type={script_type_id:#x}"
    )]
    PlaceholderIdentityChanged { entity_bits: u64, script_type_id: u64 },
    #[error("failed to detach managed script entity={entity_bits:#x} type={script_type_id:#x}: {status:?}")]
    DetachFailed {
        entity_bits: u64,
        script_type_id: u64,
        status: acacia_script_cs::StatusCode,
    },
    #[error("failed to drain managed reference handles: {0}")]
    DrainReferences(#[source] acacia_script_fields::reference_table::table_tail::ReferenceTableError),
    #[error("failed to drain post-detach managed references: {0}")]
    DrainPostDetachReferences(#[source] acacia_script_fields::reference_table::table_tail::ReferenceTableError),
    #[error("managed play teardown left a live script slot entity={entity_bits:#x} type={script_type_id:#x}")]
    LiveSlotLeftBehind { entity_bits: u64, script_type_id: u64 },
    #[error("managed play teardown left managed script storage behind")]
    StorageLeftBehind,
}

fn format_shutdown_errors(first: &ManagedPlayShutdownError, rest: &[ManagedPlayShutdownError]) -> String {
    std::iter::once(first)
        .chain(rest.iter())
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("; ")
}

/// Error shutting down a managed play session or its services.
#[derive(Debug, thiserror::Error)]
pub enum ManagedPlayShutdownError {
    #[error("{0}")]
    Owner(#[from] ManagedPlayOwnerError),
    #[error("managed play session has no administrative dispatcher")]
    MissingAdminDispatcher,
    #[error("managed play administration could not enter the world context")]
    WorldContextUnavailable,
    #[error("managed administrative play begin-exit failed with code {code}")]
    BeginExitFailed { code: i32 },
    #[error("managed administrative play exit failed with code {code}")]
    ExitFailed { code: i32 },
    #[cfg(feature = "acacia-networking")]
    #[error("failed to stop managed play network session: {0}")]
    StopNetworkSession(#[source] acacia_net::NetError),
    #[error("failed to stop standalone managed play sessions: {0}")]
    StopStandaloneSessions(#[source] acacia_scripting_core::dispatch::ManagedPlayError),
    #[cfg(feature = "acacia-http-server")]
    #[error("failed to stop managed play HTTP server: {0}")]
    StopHttpServer(#[source] acacia_http_server::HttpServerError),
    #[error("{0}")]
    ResetPacketStorage(#[source] acacia_script_cs::ffi::script::ScriptPacketStorageError),
    #[error("{0}")]
    ResetAdministrativeState(#[source] acacia_script_cs::AdministrativeResetError),
    #[error("{0}")]
    Detach(#[from] ManagedScriptDetachError),
    #[cfg(not(target_arch = "wasm32"))]
    #[error("no CoreCLR managed play runtime is loaded")]
    MissingCoreClrRuntime,
    #[cfg(not(target_arch = "wasm32"))]
    #[error("managed gameplay assembly shutdown could not enter the world context")]
    ShutdownWorldContextUnavailable,
    #[cfg(not(target_arch = "wasm32"))]
    #[error("managed gameplay assembly shutdown failed: {0}")]
    ShutdownGameplayAssembly(#[source] acacia_script_cs::hosting::runtime::ScriptingError),
    #[cfg(target_arch = "wasm32")]
    #[error("no browser managed play runtime is loaded")]
    MissingWebRuntime,
    #[error("additional panic while {stage}")]
    AdditionalPanic { stage: &'static str },
    #[error("{}", format_shutdown_errors(.first, .rest))]
    Multiple {
        #[source]
        first: Box<ManagedPlayShutdownError>,
        rest: Vec<ManagedPlayShutdownError>,
    },
}

impl ManagedPlayShutdownError {
    pub(super) fn combine(errors: Vec<Self>) -> Self {
        let mut iter = errors.into_iter();
        let first = iter.next().expect("combine requires at least one shutdown error");
        let rest: Vec<Self> = iter.collect();
        if rest.is_empty() {
            first
        } else {
            Self::Multiple {
                first: Box::new(first),
                rest,
            }
        }
    }
}

/// Error during a managed C# play reload stage.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, thiserror::Error)]
pub enum ManagedPlayReloadError {
    #[error("{0}")]
    Owner(#[from] ManagedPlayOwnerError),
    #[error("{0}")]
    Shutdown(#[from] ManagedPlayShutdownError),
    #[error("{0}")]
    Detach(#[from] ManagedScriptDetachError),
    #[error("cannot read the fields of script '{script}' before the reload: {message}")]
    ReadFieldsFailed { script: String, message: String },
    /// The rebuilt scripts cannot be loaded. The running ones were not
    /// touched, and play goes on with them.
    #[error("the rebuilt scripts cannot be loaded: {0}")]
    PrepareFailed(#[source] acacia_script_cs::hosting::runtime::ScriptingError),
    #[error("reload serialize failed with code {code}")]
    SerializeFailed { code: i32 },
    #[error("failed to enter world pointer while completing script reload")]
    CompleteWorldContextUnavailable,
    #[error("the rebuilt scripts cannot be started: {0}")]
    CompleteFailed(#[source] acacia_script_cs::hosting::runtime::ScriptingError),
    #[error("CoreCLR runtime was removed during script reload")]
    RuntimeRemoved,
    #[error("failed to re-resolve script dispatchers: {0}")]
    ReResolveDispatchers(#[source] acacia_script_cs::hosting::runtime::ScriptingError),
    #[error("failed to re-resolve play dispatcher: {0}")]
    ReResolvePlayDispatcher(#[source] acacia_script_cs::hosting::runtime::ScriptingError),
    #[error("failed to enter world pointer while activating script reload")]
    ActivateWorldContextUnavailable,
    #[error("managed play session has no administrative dispatcher")]
    MissingAdminDispatcher,
    #[error("managed play begin-generation failed with code {code}")]
    BeginGenerationFailed { code: i32 },
    #[error("{0}")]
    CachePlayData(#[source] acacia_script_cs::ffi::data_asset::DataPreCacheError),
    #[error("failed to load project settings after script reload: {0}")]
    ProjectSettings(String),
    #[error("script reload reattached {attached}/{attempted} scripts; {failed} failed")]
    ReattachFailed {
        attached: usize,
        attempted: usize,
        failed: usize,
    },
    #[error("reload deserialize failed with code {code}")]
    DeserializeFailed { code: i32 },
    #[error("{error}; managed play cleanup also failed: {cleanup}")]
    CleanupFailed {
        #[source]
        error: Box<ManagedPlayReloadError>,
        cleanup: Box<ManagedPlayError>,
    },
}

/// Error tearing down, aborting, or reloading a managed C# play session.
#[derive(Debug, thiserror::Error)]
pub enum ManagedPlayError {
    #[error("poisoned managed play teardown cannot run during active dispatch")]
    PoisonedTeardownDuringActiveDispatch,
    #[cfg(not(target_arch = "wasm32"))]
    #[error("poisoned managed play session cannot reload; tear it down first")]
    PoisonedReload,
    #[cfg(not(target_arch = "wasm32"))]
    #[error("no CoreCLR managed play runtime is loaded")]
    MissingCoreClrRuntime,
    #[error("{0}")]
    InvalidPlayOwner(#[from] ManagedPlayOwnerError),
    #[cfg(not(target_arch = "wasm32"))]
    #[error("failed to resolve script reload callbacks: {0}")]
    ResolveReloadCallbacks(#[source] acacia_script_cs::hosting::runtime::ScriptingError),
    #[cfg(not(target_arch = "wasm32"))]
    #[error("managed reload mode returned invalid value {raw_mode}")]
    InvalidReloadMode { raw_mode: i32 },
    #[error("{0}")]
    BeginShutdown(#[source] ManagedPlayShutdownError),
    #[error("{0}")]
    ShutdownSequence(#[source] ManagedPlayShutdownError),
    #[cfg(not(target_arch = "wasm32"))]
    #[error("{0}")]
    ReloadStage(#[source] ManagedPlayReloadError),
    #[cfg(not(target_arch = "wasm32"))]
    #[error("{error}; managed reload rollback failed: {rollback}")]
    ReloadRollbackFailed {
        #[source]
        error: Box<ManagedPlayReloadError>,
        rollback: Box<ManagedPlayError>,
    },
}
