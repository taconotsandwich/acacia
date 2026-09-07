use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    os::unix::process::CommandExt,
    process::{Child, Command},
    sync::{
        atomic::{AtomicI32, AtomicU64, Ordering},
        Once,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use super::supervisor::PROCESS_REGISTRY_CAPACITY;

const SPAWNING: i32 = -1;
const FREE: i32 = 0;
const CONTAINMENT_ENV: &str = "ACACIA_VERIFY_PROCESS_TOKEN";
const DISCOVERY_POLL_INTERVAL: Duration = Duration::from_millis(5);
const STABLE_DISCOVERY_PASSES: usize = 2;

static ACTIVE_PROCESS_GROUPS: [AtomicI32; PROCESS_REGISTRY_CAPACITY] =
    [const { AtomicI32::new(FREE) }; PROCESS_REGISTRY_CAPACITY];
static PENDING_SIGNAL: AtomicI32 = AtomicI32::new(0);
static TOKEN_SEQUENCE: AtomicU64 = AtomicU64::new(0);
static INSTALL_HANDLERS: Once = Once::new();
static INSTALL_ERROR: AtomicI32 = AtomicI32::new(0);

extern "C" fn record_termination_signal(signal: libc::c_int) {
    let _ = PENDING_SIGNAL.compare_exchange(0, signal, Ordering::SeqCst, Ordering::SeqCst);
    let mut active = false;
    for slot in &ACTIVE_PROCESS_GROUPS {
        let process_group = slot.load(Ordering::SeqCst);
        if process_group != FREE {
            active = true;
        }
        if process_group > 0 {
            unsafe {
                libc::kill(-process_group, libc::SIGSTOP);
            }
        }
    }
    if !active {
        unsafe {
            libc::_exit(128 + signal);
        }
    }
}

pub(super) fn prepare(command: &mut Command) -> io::Result<ProcessGroupReservation> {
    install_handlers()?;
    let mut reservation = ProcessGroupReservation::reserve()?;
    if let Some(signal) = pending_signal() {
        return Err(super::unix_interrupted_error(signal));
    }
    let marker = containment_marker();
    command.env(CONTAINMENT_ENV, &marker);
    command.process_group(0);
    reservation.marker = marker;
    Ok(reservation)
}

fn install_handlers() -> io::Result<()> {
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

fn containment_marker() -> String {
    let sequence = TOKEN_SEQUENCE.fetch_add(1, Ordering::SeqCst);
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!(
        "acacia-verify-{}-{sequence}-{timestamp}",
        std::process::id()
    )
}

pub(super) struct ProcessGroupReservation {
    index: usize,
    marker: String,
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
                    marker: String::new(),
                    reserved: true,
                });
            }
        }
        Err(io::Error::other(
            "verifier process-group registry exhausted",
        ))
    }

    pub(super) fn register(mut self, child: &Child) -> Containment {
        let process_group = i32::try_from(child.id()).expect("OS child PID must fit in i32");
        ACTIVE_PROCESS_GROUPS[self.index]
            .compare_exchange(SPAWNING, process_group, Ordering::SeqCst, Ordering::SeqCst)
            .expect("verifier process-group reservation changed before registration");
        self.reserved = false;
        if pending_signal().is_some() {
            let _ = signal_group(process_group, libc::SIGSTOP);
        }
        Containment {
            registration_index: self.index,
            root_pid: process_group,
            process_group,
            marker: std::mem::take(&mut self.marker),
            known: BTreeSet::from([process_group]),
            disowned: BTreeSet::new(),
            #[cfg(test)]
            snapshot_command_factory: None,
        }
    }

    fn abort(&mut self) {
        if !self.reserved {
            return;
        }
        ACTIVE_PROCESS_GROUPS[self.index]
            .compare_exchange(SPAWNING, FREE, Ordering::SeqCst, Ordering::SeqCst)
            .expect("verifier process-group reservation changed before abort");
        self.reserved = false;
    }
}

impl Drop for ProcessGroupReservation {
    fn drop(&mut self) {
        self.abort();
    }
}

pub(super) fn pending_signal() -> Option<i32> {
    match PENDING_SIGNAL.load(Ordering::SeqCst) {
        0 => None,
        signal => Some(signal),
    }
}

pub(super) struct Containment {
    registration_index: usize,
    root_pid: i32,
    process_group: i32,
    marker: String,
    known: BTreeSet<i32>,
    disowned: BTreeSet<i32>,
    #[cfg(test)]
    snapshot_command_factory: Option<fn() -> Command>,
}

impl Containment {
    pub(super) fn freeze_and_terminate(&mut self, deadline: Instant) -> io::Result<()> {
        signal_group(self.process_group, libc::SIGSTOP)?;
        let mut stable_passes = 0;
        while stable_passes < STABLE_DISCOVERY_PASSES {
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "timed out discovering verifier child descendants",
                ));
            }
            let records = self.process_snapshot(deadline)?;
            let discovered = discover_descendants(self.discovery_root(), &self.owned(), &records);
            let previous_len = self.known.len();
            self.known.extend(discovered);
            for process_id in self.owned() {
                self.signal_one(process_id, libc::SIGSTOP)?;
            }
            if self.known.len() == previous_len {
                stable_passes += 1;
            } else {
                stable_passes = 0;
            }
            thread::sleep(
                DISCOVERY_POLL_INTERVAL.min(deadline.saturating_duration_since(Instant::now())),
            );
        }

        for process_id in self.owned().into_iter().rev() {
            self.signal_one(process_id, libc::SIGKILL)?;
        }
        signal_group(self.process_group, libc::SIGKILL)?;
        Ok(())
    }

    pub(super) fn prove_gone(&mut self, deadline: Instant) -> io::Result<()> {
        loop {
            let records = self.process_snapshot(deadline)?;
            let discovered = discover_descendants(self.discovery_root(), &self.owned(), &records);
            self.known.extend(discovered);
            let owned = self.owned();
            let remaining = records
                .iter()
                .filter(|record| record.marked || owned.contains(&record.pid))
                .map(|record| record.pid)
                .filter(|process_id| !self.disowned.contains(process_id))
                .collect::<Vec<_>>();
            if remaining.is_empty() {
                return Ok(());
            }
            for process_id in remaining {
                self.signal_one(process_id, libc::SIGKILL)?;
            }
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "verifier child descendants did not terminate",
                ));
            }
            thread::sleep(
                DISCOVERY_POLL_INTERVAL.min(deadline.saturating_duration_since(Instant::now())),
            );
        }
    }

    /// The identifiers still worth signalling: everything discovered under the
    /// root that has not proven to belong to somebody else.
    fn owned(&self) -> BTreeSet<i32> {
        self.known.difference(&self.disowned).copied().collect()
    }

    /// The root identifier while it is still ours. The root is reaped before
    /// the cleanup proof runs, so its number can be recycled; once that has
    /// happened it must not seed discovery with another owner's children.
    fn discovery_root(&self) -> i32 {
        if self.disowned.contains(&self.root_pid) {
            -1
        } else {
            self.root_pid
        }
    }

    fn signal_one(&mut self, process_id: i32, signal: i32) -> io::Result<()> {
        if signal_process(process_id, signal)? == SignalReach::Disowned {
            self.disowned.insert(process_id);
        }
        Ok(())
    }

    pub(super) fn complete_registration(&self) -> io::Result<Option<i32>> {
        ACTIVE_PROCESS_GROUPS[self.registration_index]
            .compare_exchange(self.process_group, FREE, Ordering::SeqCst, Ordering::SeqCst)
            .map_err(|actual| {
                io::Error::other(format!(
                    "active verifier process group changed unexpectedly to {actual}"
                ))
            })?;
        Ok(pending_signal())
    }

    fn process_snapshot(&self, deadline: Instant) -> io::Result<Vec<ProcessRecord>> {
        #[cfg(test)]
        if let Some(factory) = self.snapshot_command_factory {
            return process_snapshot_from(&mut factory(), &self.marker, deadline);
        }
        let mut command = Command::new("/bin/ps");
        // Pure BSD syntax: procps rejects mixing "eww" with "-axo" ("must set
        // personality to get -x option"); this form works on macOS and Linux.
        command.args(["axewwo", "pid=,ppid=,command="]);
        process_snapshot_from(&mut command, &self.marker, deadline)
    }

    #[cfg(test)]
    pub(super) fn set_snapshot_command_factory(&mut self, factory: fn() -> Command) {
        self.snapshot_command_factory = Some(factory);
    }
}

#[derive(Clone, Copy)]
struct ProcessRecord {
    pid: i32,
    parent: i32,
    marked: bool,
}

fn process_snapshot_from(
    command: &mut Command,
    marker: &str,
    deadline: Instant,
) -> io::Result<Vec<ProcessRecord>> {
    let output = super::run_direct_captured_command_until(command, deadline)?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "process inventory failed with {}",
            output.status
        )));
    }
    let marker_field = format!("{CONTAINMENT_ENV}={marker}");
    let mut records = Vec::new();
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let mut fields = line.split_whitespace();
        let Some(pid) = fields.next().and_then(|field| field.parse::<i32>().ok()) else {
            continue;
        };
        let Some(parent) = fields.next().and_then(|field| field.parse::<i32>().ok()) else {
            continue;
        };
        records.push(ProcessRecord {
            pid,
            parent,
            marked: fields.any(|field| field == marker_field),
        });
    }
    Ok(records)
}

fn discover_descendants(
    root_pid: i32,
    known: &BTreeSet<i32>,
    records: &[ProcessRecord],
) -> BTreeSet<i32> {
    let by_parent =
        records
            .iter()
            .fold(BTreeMap::<i32, Vec<i32>>::new(), |mut children, record| {
                children.entry(record.parent).or_default().push(record.pid);
                children
            });
    let mut discovered = records
        .iter()
        .filter(|record| record.marked || record.pid == root_pid || known.contains(&record.pid))
        .map(|record| record.pid)
        .collect::<BTreeSet<_>>();
    let mut frontier = discovered.iter().copied().collect::<Vec<_>>();
    while let Some(parent) = frontier.pop() {
        for child in by_parent.get(&parent).into_iter().flatten() {
            if discovered.insert(*child) {
                frontier.push(*child);
            }
        }
    }
    discovered.remove(&(std::process::id() as i32));
    discovered.retain(|process_id| *process_id > 1);
    discovered
}

/// Whether a signal reached a process this verifier still owns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SignalReach {
    /// The signal was delivered, so the target is still ours to account for.
    Delivered,
    /// The target is no longer a process this verifier can act on. It either
    /// left the process table or its number now belongs to somebody else: the
    /// kernel lets a sender signal any process sharing its real user id, and
    /// every process the verifier spawns inherits that id, so a refusal proves
    /// the number was recycled rather than that a descendant escaped.
    Disowned,
}

fn signal_group(process_group: i32, signal: i32) -> io::Result<SignalReach> {
    signal_target(-process_group, signal)
}

fn signal_process(process_id: i32, signal: i32) -> io::Result<SignalReach> {
    signal_target(process_id, signal)
}

fn signal_target(target: i32, signal: i32) -> io::Result<SignalReach> {
    let result = unsafe { libc::kill(target, signal) };
    if result == 0 {
        return Ok(SignalReach::Delivered);
    }
    let error = io::Error::last_os_error();
    signal_failure(error)
}

fn signal_failure(error: io::Error) -> io::Result<SignalReach> {
    match error.raw_os_error() {
        Some(libc::ESRCH) | Some(libc::EPERM) => Ok(SignalReach::Disowned),
        _ => Err(error),
    }
}

#[cfg(test)]
#[path = "../tests/verify/process/unix.rs"]
mod tests;
