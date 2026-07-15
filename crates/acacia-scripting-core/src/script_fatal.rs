//! The managed->native fatal channel for engine-access violations.
//!
//! Ordinary user-script exceptions are contained by the managed script guard
//! (`Acacia.Engine.ScriptBridge.Guard`): logged and swallowed so one buggy
//! callback never tears down the frame. A distinct class of failure -- user code
//! touching engine state it must not (a destroyed node's field storage, a
//! detached script's storage, or engine data from off the engine's script
//! thread) -- is *not* a recoverable gameplay error. Continuing would run the
//! game on corrupt or racing state, so it is surfaced loudly instead of hidden.
//!
//! The managed guard classifies those as a dedicated `EngineAccessException` and
//! reports them through the [`acacia_script_report_engine_access_fatal`] FFI
//! (`crates/acacia-scripting-ffi/src/ffi/script/fatal.rs`), which records the
//! violation here. A managed exception must never unwind across the
//! managed->native boundary (undefined behaviour under NativeAOT), so the guard
//! returns normally after reporting. The native dispatch loops instead poll
//! [`bail_if_fatal`] immediately after each managed callback returns and, when a
//! fatal was recorded, panic with the recorded context.
//!
//! That panic rides the engine's existing tick-panic machinery: the editor play
//! backend catches it via `App::update_guarded` and ends play; a standalone
//! runtime runs the callback unguarded and aborts loudly. Because the panic
//! halts the dispatch loop, no further managed callback runs after a fatal is
//! reported within that dispatch window -- the charter's "no further callbacks"
//! guarantee.
//!
//! The record is thread-local so concurrently scheduled managed packets cannot
//! overwrite one another's fatal state.

use std::cell::RefCell;

/// The kind of engine-access contract a script violated.
///
/// Mirrors the managed `Acacia.Engine.EngineAccessViolation` enum; the numeric
/// discriminants are part of the FFI contract carried by
/// [`acacia_script_report_engine_access_fatal`] and must stay in sync with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum EngineAccessViolation {
    /// The script's node was destroyed; its field storage no longer exists.
    DeadEntity = 0,
    /// The script is not attached to its node (detached, or never attached).
    DetachedScript = 1,
    /// Engine state was touched from a thread other than the script thread.
    OffThread = 2,
    /// No engine world is bound on the current thread (accessed outside a
    /// dispatch window).
    NoActiveWorld = 3,
    /// An unrecognized violation code arrived across the FFI. Retained rather
    /// than dropped so a mismatched managed layer can never be silently ignored.
    Unknown = u32::MAX,
}

impl EngineAccessViolation {
    /// Map a raw FFI discriminant to a violation, tolerating unknown codes.
    pub fn from_raw(raw: u32) -> Self {
        match raw {
            0 => Self::DeadEntity,
            1 => Self::DetachedScript,
            2 => Self::OffThread,
            3 => Self::NoActiveWorld,
            _ => Self::Unknown,
        }
    }

    /// A short human-readable label used in the fatal panic message.
    pub fn label(self) -> &'static str {
        match self {
            Self::DeadEntity => "dead-entity field access",
            Self::DetachedScript => "detached-script field access",
            Self::OffThread => "off-thread engine access",
            Self::NoActiveWorld => "no-active-world engine access",
            Self::Unknown => "unknown engine-access violation",
        }
    }
}

/// A recorded engine-access fatal, awaiting the dispatch loop's poll.
#[derive(Clone, Debug)]
pub struct EngineAccessFatal {
    /// Which engine-access contract was violated.
    pub violation: EngineAccessViolation,
    /// Packed bits of the offending script's node, or `0` if unknown.
    pub entity_bits: u64,
    /// Hash id of the offending script type, or `0` if unknown.
    pub script_type_id: u64,
    /// The managed-side actionable message (script type, node, what was touched).
    pub message: String,
}

impl EngineAccessFatal {
    /// The panic message surfaced through the tick-panic machinery.
    pub(crate) fn panic_message(&self) -> String {
        format!(
            "engine-access violation in script callback: {} (node bits {:#x}, script type id {:#x}): {}",
            self.violation.label(),
            self.entity_bits,
            self.script_type_id,
            self.message
        )
    }
}

thread_local! {
    /// First-report-wins slot for the current dispatch window. Cleared by
    /// [`take`] (and therefore by [`bail_if_fatal`]).
    static PENDING: RefCell<Option<EngineAccessFatal>> = const { RefCell::new(None) };
}

/// Record an engine-access fatal for the current thread. First report wins: a
/// second report in the same window is ignored so the original (root) violation
/// is the one surfaced. Never panics -- it is called from the managed guard,
/// which must return normally across the FFI boundary.
pub fn report(fatal: EngineAccessFatal) {
    PENDING.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.is_none() {
            *slot = Some(fatal);
        }
    });
}

/// Whether a fatal is pending on the current thread.
pub fn is_pending() -> bool {
    PENDING.with(|slot| slot.borrow().is_some())
}

/// Take the pending fatal (if any), clearing the slot.
pub fn take() -> Option<EngineAccessFatal> {
    PENDING.with(|slot| slot.borrow_mut().take())
}

/// Clear any pending fatal without surfacing it.
pub fn clear() {
    PENDING.with(|slot| *slot.borrow_mut() = None);
}

pub(crate) struct DispatchFatalScope;

impl DispatchFatalScope {
    pub(crate) fn enter() -> Self {
        clear();
        Self
    }

    pub(crate) fn take(&self) -> Option<EngineAccessFatal> {
        take()
    }
}

impl Drop for DispatchFatalScope {
    fn drop(&mut self) {
        clear();
    }
}

pub(crate) fn with_fatal_context(message: String, fatal: Option<&EngineAccessFatal>) -> String {
    match fatal {
        Some(fatal) => format!("{message}; {}", fatal.panic_message()),
        None => message,
    }
}

pub(crate) fn bail_with_fatal(fatal: Option<EngineAccessFatal>) {
    if let Some(fatal) = fatal {
        panic!("{}", fatal.panic_message());
    }
}

/// Poll the fatal slot immediately after a managed callback returns. If a fatal
/// was recorded, take it and panic with its context, halting the dispatch loop
/// so no further managed callback runs in this window. The panic is caught by
/// the engine's tick-panic machinery (editor: play ends; standalone: abort).
#[inline]
pub fn bail_if_fatal() {
    if let Some(fatal) = take() {
        panic!("{}", fatal.panic_message());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(violation: EngineAccessViolation) -> EngineAccessFatal {
        EngineAccessFatal {
            violation,
            entity_bits: 0x2_0000_0007,
            script_type_id: 0xdead_beef,
            message: "PlayerController touched dead node storage".to_owned(),
        }
    }

    #[test]
    fn report_then_take_roundtrips_and_clears() {
        clear();
        assert!(!is_pending());

        report(sample(EngineAccessViolation::DeadEntity));
        assert!(is_pending());

        let taken = take().expect("a fatal was reported");
        assert_eq!(taken.violation, EngineAccessViolation::DeadEntity);
        assert_eq!(taken.entity_bits, 0x2_0000_0007);
        assert_eq!(taken.script_type_id, 0xdead_beef);
        assert!(taken.message.contains("dead node storage"));

        // The slot is emptied by the take.
        assert!(!is_pending());
        assert!(take().is_none());
    }

    #[test]
    fn first_report_wins() {
        clear();
        report(sample(EngineAccessViolation::DeadEntity));
        // A second, different violation in the same window must not overwrite
        // the root cause.
        report(sample(EngineAccessViolation::OffThread));

        let taken = take().expect("a fatal was reported");
        assert_eq!(taken.violation, EngineAccessViolation::DeadEntity);
        clear();
    }

    #[test]
    fn bail_if_fatal_is_noop_when_clear() {
        clear();
        // Must not panic when nothing is pending.
        bail_if_fatal();
        assert!(!is_pending());
    }

    #[test]
    fn bail_if_fatal_panics_and_clears_when_pending() {
        clear();
        report(sample(EngineAccessViolation::NoActiveWorld));

        let result = std::panic::catch_unwind(bail_if_fatal);
        assert!(result.is_err(), "a pending fatal must panic");

        // The panic path took the record, so the slot is clean for the next
        // window on this thread.
        assert!(!is_pending());
    }

    #[test]
    fn unknown_raw_code_is_retained() {
        assert_eq!(
            EngineAccessViolation::from_raw(4),
            EngineAccessViolation::Unknown
        );
        assert_eq!(
            EngineAccessViolation::from_raw(0),
            EngineAccessViolation::DeadEntity
        );
    }
}
