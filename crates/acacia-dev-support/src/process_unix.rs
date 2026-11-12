use std::{
    io,
    os::unix::process::CommandExt,
    process::{Child, Command},
    sync::{
        Once,
        atomic::{AtomicI32, Ordering},
    },
};

const PROCESS_REGISTRY_CAPACITY: usize = 512;
const SPAWNING: i32 = -1;
const FREE: i32 = 0;

static ACTIVE_PROCESS_GROUPS: [AtomicI32; PROCESS_REGISTRY_CAPACITY] =
    [const { AtomicI32::new(FREE) }; PROCESS_REGISTRY_CAPACITY];
static PENDING_SIGNAL: AtomicI32 = AtomicI32::new(0);
static INSTALL_HANDLERS: Once = Once::new();
static INSTALL_ERROR: AtomicI32 = AtomicI32::new(0);

/// Records the first termination signal and kills every registered helper
/// group. With no helper running there is nothing to clean, so the verifier
/// exits the way the default action would have reported it.
extern "C" fn record_termination_signal(signal: libc::c_int) {
    let _ = PENDING_SIGNAL.compare_exchange(0, signal, Ordering::SeqCst, Ordering::SeqCst);
    let mut active = false;
    for slot in &ACTIVE_PROCESS_GROUPS {
        let process_group = slot.load(Ordering::SeqCst);
        if process_group != FREE {
            active = true;
        }
        if process_group > 0 {
            // SAFETY: This runs in a signal handler, and `kill` is async-signal-safe and takes
            // integers only. A positive slot holds a child PID stored by `register` for a command
            // that `prepare` gave `process_group(0)`, so `-process_group` targets that helper's own
            // group and never the `-1` broadcast.
            unsafe {
                libc::kill(-process_group, libc::SIGKILL);
            }
        }
    }
    if !active {
        // SAFETY: `_exit` is async-signal-safe and skips Rust destructors and atexit handlers,
        // which must not run inside a signal handler; it is reached only when no helper slot is in
        // use, so no registered group is left behind.
        unsafe {
            libc::_exit(128 + signal);
        }
    }
}

pub(super) fn prepare(command: &mut Command) -> io::Result<ProcessGroupReservation> {
    install_handlers()?;
    let reservation = ProcessGroupReservation::reserve()?;
    if let Some(signal) = pending_signal() {
        return Err(super::unix_interrupted_error(signal));
    }
    command.process_group(0);
    Ok(reservation)
}

fn install_handlers() -> io::Result<()> {
    // SAFETY: `Once` runs this body exactly once. All-zero bytes are a valid `libc::sigaction`,
    // `sigemptyset` initializes its mask in place on this frame, and `sigaction` only reads
    // `action` (a null old-action pointer is allowed). The handler `record_termination_signal` is
    // an `extern "C" fn(c_int)`, the signature required without `SA_SIGINFO`, and uses only
    // atomics, `kill`, and `_exit`, all async-signal-safe.
    INSTALL_HANDLERS.call_once(|| unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = record_termination_signal as *const () as usize;
        libc::sigemptyset(&mut action.sa_mask);
        action.sa_flags = libc::SA_RESTART;
        for signal in [libc::SIGHUP, libc::SIGINT, libc::SIGQUIT, libc::SIGTERM] {
            if libc::sigaction(signal, &action, std::ptr::null_mut()) != 0 {
                INSTALL_ERROR.store(
                    io::Error::last_os_error().raw_os_error().unwrap_or(-1),
                    Ordering::SeqCst,
                );
                break;
            }
        }
    });
    let error = INSTALL_ERROR.load(Ordering::SeqCst);
    if error == 0 {
        Ok(())
    } else if error > 0 {
        Err(io::Error::from_raw_os_error(error))
    } else {
        Err(io::Error::other("install verifier signal handlers"))
    }
}

/// A registry slot held while the helper spawns, so a signal arriving in
/// that window keeps the verifier alive until the group can be killed.
pub(super) struct ProcessGroupReservation {
    index: usize,
    reserved: bool,
}

impl ProcessGroupReservation {
    fn reserve() -> io::Result<Self> {
        for (index, slot) in ACTIVE_PROCESS_GROUPS.iter().enumerate() {
            if slot
                .compare_exchange(FREE, SPAWNING, Ordering::SeqCst, Ordering::SeqCst)
                .is_ok()
            {
                return Ok(Self {
                    index,
                    reserved: true,
                });
            }
        }
        Err(io::Error::other(
            "verifier process-group registry exhausted",
        ))
    }

    pub(super) fn register(mut self, child: &Child) -> ProcessGroup {
        let process_group = i32::try_from(child.id()).expect("OS child PID must fit in i32");
        ACTIVE_PROCESS_GROUPS[self.index]
            .compare_exchange(SPAWNING, process_group, Ordering::SeqCst, Ordering::SeqCst)
            .expect("verifier process-group reservation changed before registration");
        self.reserved = false;
        let group = ProcessGroup {
            index: self.index,
            process_group,
        };
        if pending_signal().is_some() {
            group.kill();
        }
        group
    }
}

impl Drop for ProcessGroupReservation {
    fn drop(&mut self) {
        if !self.reserved {
            return;
        }
        ACTIVE_PROCESS_GROUPS[self.index]
            .compare_exchange(SPAWNING, FREE, Ordering::SeqCst, Ordering::SeqCst)
            .expect("verifier process-group reservation changed before abort");
    }
}

/// A helper's registered process group.
pub(super) struct ProcessGroup {
    index: usize,
    process_group: i32,
}

impl ProcessGroup {
    /// Kills every process left in the group. An empty group (ESRCH) or one
    /// whose number now belongs to somebody else (EPERM) has nothing of ours
    /// left to kill.
    pub(super) fn kill(&self) {
        // SAFETY: `kill` takes integers only. `self.process_group` is the positive child PID
        // `register` stored for a child spawned with `process_group(0)`, so this signals that one
        // group; if it is already empty or its number was reused, `kill` fails with `ESRCH` or
        // `EPERM`, which is ignored.
        unsafe {
            libc::kill(-self.process_group, libc::SIGKILL);
        }
    }

    pub(super) fn release(self) {
        ACTIVE_PROCESS_GROUPS[self.index]
            .compare_exchange(self.process_group, FREE, Ordering::SeqCst, Ordering::SeqCst)
            .expect("active verifier process group changed before release");
    }
}

pub(super) fn pending_signal() -> Option<i32> {
    match PENDING_SIGNAL.load(Ordering::SeqCst) {
        0 => None,
        signal => Some(signal),
    }
}
