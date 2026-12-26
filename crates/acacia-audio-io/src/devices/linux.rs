use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
#[cfg(any(feature = "pulseaudio", feature = "pipewire"))]
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::{JoinHandle, Thread};
use std::time::{Duration, Instant};

mod inotify;
#[cfg(feature = "pipewire")]
mod pipewire;
#[cfg(feature = "pulseaudio")]
mod pulse;

use inotify::InotifySet;
#[cfg(test)]
use inotify::{WatchKind, WatchSpec};

const COALESCE_QUIET: Duration = Duration::from_millis(50);
const COALESCE_MAX: Duration = Duration::from_millis(250);

#[cfg(any(feature = "pulseaudio", feature = "pipewire"))]
pub(crate) const fn server_is_covered(compiled: bool, socket_exists: bool, subscribed: bool) -> bool {
    !compiled || !socket_exists || subscribed
}

#[derive(Clone)]
pub(crate) struct WakeTarget {
    thread: Thread,
    active: Arc<AtomicBool>,
    wakes: Arc<AtomicU64>,
}

impl WakeTarget {
    fn new(thread: Thread) -> Self {
        Self {
            thread,
            active: Arc::new(AtomicBool::new(true)),
            wakes: Arc::new(AtomicU64::new(0)),
        }
    }

    pub(crate) fn notify(&self) {
        if self.active.load(Ordering::Acquire) {
            self.wakes.fetch_add(1, Ordering::AcqRel);
            self.thread.unpark();
        }
    }

    fn deactivate(&self) {
        self.active.store(false, Ordering::Release);
    }

    #[cfg(test)]
    pub(crate) fn wakes(&self) -> u64 {
        self.wakes.load(Ordering::Acquire)
    }
}

pub(crate) struct WakeSignal {
    fd: OwnedFd,
}

impl WakeSignal {
    fn new() -> Result<Self, String> {
        // SAFETY: `eventfd` takes scalar flags and returns a new owned fd or -1.
        let raw = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
        if raw < 0 {
            return Err(format!("Linux audio eventfd failed: {}", io::Error::last_os_error()));
        }
        // SAFETY: `raw` is a fresh file descriptor returned by `eventfd`.
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };
        Ok(Self { fd })
    }

    fn as_raw_fd(&self) -> RawFd {
        self.fd.as_raw_fd()
    }

    pub(crate) fn signal(&self) {
        let value = 1u64.to_ne_bytes();
        // SAFETY: `self.fd` is live and `value` points to 8 initialized bytes.
        let _ = unsafe { libc::write(self.fd.as_raw_fd(), value.as_ptr().cast(), value.len()) };
    }

    fn drain(&self) {
        let mut buf = [0u8; 8];
        loop {
            // SAFETY: `self.fd` is non-blocking and `buf` is 8 writable bytes.
            let read = unsafe { libc::read(self.fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
            if read <= 0 {
                break;
            }
        }
    }
}

pub(crate) struct CoverageState {
    covered: AtomicBool,
    retry_requested: AtomicBool,
    pub(crate) wake: WakeSignal,
}

impl CoverageState {
    fn new(initial_covered: bool) -> Result<Self, String> {
        Ok(Self {
            covered: AtomicBool::new(initial_covered),
            retry_requested: AtomicBool::new(false),
            wake: WakeSignal::new()?,
        })
    }

    fn set_covered(&self, next: bool, target: &WakeTarget) {
        if self.covered.swap(next, Ordering::AcqRel) != next {
            target.notify();
        }
    }

    pub(crate) fn request_retry(&self) {
        self.retry_requested.store(true, Ordering::Release);
        self.wake.signal();
    }

    fn take_retry(&self) -> bool {
        self.retry_requested.swap(false, Ordering::AcqRel)
    }
}

struct WorkerExitGuard<'a> {
    coverage: &'a CoverageState,
    target: &'a WakeTarget,
}

impl Drop for WorkerExitGuard<'_> {
    fn drop(&mut self) {
        self.coverage.set_covered(false, self.target);
    }
}

struct WorkerOptions {
    #[cfg(any(feature = "pulseaudio", feature = "pipewire"))]
    enable_servers: bool,
    #[cfg(feature = "pulseaudio")]
    pulse_socket: Option<PathBuf>,
    #[cfg(feature = "pipewire")]
    pw_socket: Option<PathBuf>,
}

fn initial_servers_covered(options: &WorkerOptions) -> bool {
    #[cfg(not(any(feature = "pulseaudio", feature = "pipewire")))]
    let _ = options;
    #[cfg(feature = "pulseaudio")]
    let pulse_ok = server_is_covered(
        true,
        pulse::socket_exists(options.enable_servers, options.pulse_socket.as_deref()),
        false,
    );
    #[cfg(not(feature = "pulseaudio"))]
    let pulse_ok = true;

    #[cfg(feature = "pipewire")]
    let pw_ok = server_is_covered(
        true,
        pipewire::socket_exists(options.enable_servers, options.pw_socket.as_deref()),
        false,
    );
    #[cfg(not(feature = "pipewire"))]
    let pw_ok = true;

    pulse_ok && pw_ok
}

fn poll_once(
    wake: &WakeSignal,
    inotify: &InotifySet,
    #[cfg(feature = "pulseaudio")] pulse_sub: Option<&pulse::PulseSubscriber>,
    timeout_ms: libc::c_int,
) -> Result<(bool, bool, bool), io::Error> {
    let mut fds = [
        libc::pollfd {
            fd: wake.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        },
        libc::pollfd {
            fd: inotify.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        },
        libc::pollfd {
            fd: -1,
            events: libc::POLLIN,
            revents: 0,
        },
    ];
    #[cfg(feature = "pulseaudio")]
    let nfds: libc::nfds_t = if let Some(sub) = pulse_sub {
        fds[2].fd = sub.as_raw_fd();
        3
    } else {
        2
    };
    #[cfg(not(feature = "pulseaudio"))]
    let nfds: libc::nfds_t = 2;
    // SAFETY: `fds[..nfds]` is initialized and valid for the duration of `poll`.
    let rc = unsafe { libc::poll(fds.as_mut_ptr(), nfds, timeout_ms) };
    if rc < 0 {
        let err = io::Error::last_os_error();
        if err.kind() == io::ErrorKind::Interrupted {
            return Ok((false, false, false));
        }
        return Err(err);
    }
    Ok((fds[0].revents != 0, fds[1].revents != 0, fds[2].revents != 0))
}

fn coalesce_timeout_ms(pending: Option<(Instant, Instant)>) -> Option<libc::c_int> {
    let Some((first, last)) = pending else {
        return Some(-1);
    };
    let now = Instant::now();
    let deadline = (last + COALESCE_QUIET).min(first + COALESCE_MAX);
    let remaining = deadline.checked_duration_since(now)?;
    Some(remaining.as_millis().clamp(1, i32::MAX as u128) as libc::c_int)
}

fn compute_covered(
    inotify: &InotifySet,
    options: &WorkerOptions,
    #[cfg(feature = "pulseaudio")] pulse_sub: Option<&pulse::PulseSubscriber>,
    #[cfg(feature = "pipewire")] pw_sub: &pipewire::PipeWireSubscriber,
) -> bool {
    #[cfg(not(any(feature = "pulseaudio", feature = "pipewire")))]
    let _ = options;
    if !inotify.all_watched() {
        return false;
    }
    #[cfg(feature = "pulseaudio")]
    if !server_is_covered(
        true,
        pulse::socket_exists(options.enable_servers, options.pulse_socket.as_deref()),
        pulse_sub.is_some(),
    ) {
        return false;
    }
    #[cfg(feature = "pipewire")]
    if !server_is_covered(
        true,
        pipewire::socket_exists(options.enable_servers, options.pw_socket.as_deref()),
        pw_sub.is_subscribed(),
    ) {
        return false;
    }
    true
}

fn run_worker(
    target: WakeTarget,
    stopping: Arc<AtomicBool>,
    coverage: Arc<CoverageState>,
    mut inotify: InotifySet,
    options: WorkerOptions,
) {
    let _exit_guard = WorkerExitGuard {
        coverage: &coverage,
        target: &target,
    };
    #[cfg(feature = "pulseaudio")]
    let mut pulse_sub = (options.enable_servers || options.pulse_socket.is_some())
        .then(|| pulse::PulseSubscriber::connect(&stopping, options.pulse_socket.as_deref()))
        .flatten();
    #[cfg(feature = "pipewire")]
    let mut pw_sub = pipewire::PipeWireSubscriber::new(options.enable_servers, Arc::clone(&coverage));
    #[cfg(feature = "pipewire")]
    pw_sub.ensure_connected(&target, options.pw_socket.as_deref());

    let mut pending: Option<(Instant, Instant)> = None;
    while !stopping.load(Ordering::Acquire) {
        let covered = compute_covered(
            &inotify,
            &options,
            #[cfg(feature = "pulseaudio")]
            pulse_sub.as_ref(),
            #[cfg(feature = "pipewire")]
            &pw_sub,
        );
        coverage.set_covered(covered, &target);

        let Some(timeout_ms) = coalesce_timeout_ms(pending) else {
            pending = None;
            target.notify();
            continue;
        };
        let Ok((wake_ready, inotify_ready, pulse_ready)) = poll_once(
            &coverage.wake,
            &inotify,
            #[cfg(feature = "pulseaudio")]
            pulse_sub.as_ref(),
            timeout_ms,
        ) else {
            break;
        };
        if stopping.load(Ordering::Acquire) {
            coverage.wake.drain();
            break;
        }
        let mut saw_event = false;
        let mut reconnect = false;
        if wake_ready {
            coverage.wake.drain();
            if coverage.take_retry() {
                let (promoted, socket_promoted) = inotify.attach_missing();
                saw_event |= promoted;
                reconnect = true;
                let _ = socket_promoted;
            }
        }
        if !wake_ready && !inotify_ready && !pulse_ready && pending.is_some() {
            pending = None;
            target.notify();
            continue;
        }
        if inotify_ready {
            match inotify.drain() {
                Ok((rel, sock)) => {
                    saw_event |= rel;
                    reconnect |= sock;
                }
                Err(_) => break,
            }
        }
        #[cfg(feature = "pulseaudio")]
        if pulse_ready && let Some(sub) = pulse_sub.as_mut() {
            match sub.drain() {
                pulse::PulseOutcome::Idle => {}
                pulse::PulseOutcome::Event => saw_event = true,
                pulse::PulseOutcome::Disconnected => {
                    pulse_sub = None;
                    saw_event = true;
                    reconnect = true;
                }
            }
        }
        #[cfg(not(feature = "pulseaudio"))]
        let _ = pulse_ready;

        if reconnect && !stopping.load(Ordering::Acquire) {
            #[cfg(feature = "pulseaudio")]
            if pulse_sub.is_none() && (options.enable_servers || options.pulse_socket.is_some()) {
                pulse_sub = pulse::PulseSubscriber::connect(&stopping, options.pulse_socket.as_deref());
            }
            #[cfg(feature = "pipewire")]
            pw_sub.ensure_connected(&target, options.pw_socket.as_deref());
        }
        #[cfg(not(any(feature = "pulseaudio", feature = "pipewire")))]
        let _ = reconnect;

        if saw_event {
            let now = Instant::now();
            pending = Some(match pending {
                Some((first, _)) => (first, now),
                None => (now, now),
            });
        }
    }
}

/// Event-driven Linux audio device notifications via `inotify` and `eventfd`,
/// plus optional PulseAudio and PipeWire subscriptions when those features are
/// compiled in. Reports live coverage so the native watcher falls back to
/// periodic polling and retries whenever any watch or server subscription is
/// missing.
pub(super) struct Notifications {
    target: WakeTarget,
    stopping: Arc<AtomicBool>,
    coverage: Arc<CoverageState>,
    thread: Option<JoinHandle<()>>,
    #[cfg(test)]
    fail_drain: Arc<AtomicBool>,
}

impl Notifications {
    pub(super) fn new(thread: Thread) -> Result<Self, String> {
        Self::start(
            thread,
            inotify::default_watch_specs(),
            WorkerOptions {
                #[cfg(any(feature = "pulseaudio", feature = "pipewire"))]
                enable_servers: true,
                #[cfg(feature = "pulseaudio")]
                pulse_socket: None,
                #[cfg(feature = "pipewire")]
                pw_socket: None,
            },
        )
    }

    pub(super) fn poll_coverage(&self) -> bool {
        let covered = self.coverage.covered.load(Ordering::Acquire);
        if !covered {
            self.coverage.request_retry();
        }
        covered
    }

    fn start(thread: Thread, specs: Vec<inotify::WatchSpec>, options: WorkerOptions) -> Result<Self, String> {
        let inotify = InotifySet::new(specs)?;
        #[cfg(test)]
        let fail_drain = Arc::clone(&inotify.fail_drain);
        let initial_covered = inotify.all_watched() && initial_servers_covered(&options);
        let coverage = Arc::new(CoverageState::new(initial_covered)?);
        let target = WakeTarget::new(thread);
        let stopping = Arc::new(AtomicBool::new(false));
        let worker_target = target.clone();
        let worker_stopping = Arc::clone(&stopping);
        let worker_coverage = Arc::clone(&coverage);
        let handle = std::thread::Builder::new()
            .name("acacia-audio-notify".into())
            .spawn(move || run_worker(worker_target, worker_stopping, worker_coverage, inotify, options))
            .map_err(|error| format!("Linux audio notification thread failed: {error}"))?;
        Ok(Self {
            target,
            stopping,
            coverage,
            thread: Some(handle),
            #[cfg(test)]
            fail_drain,
        })
    }

    #[cfg(test)]
    pub(crate) fn wake_count(&self) -> u64 {
        self.target.wakes()
    }

    #[cfg(test)]
    pub(crate) fn wake_counter(&self) -> Arc<AtomicU64> {
        Arc::clone(&self.target.wakes)
    }

    #[cfg(test)]
    pub(crate) fn inject_drain_error(&self) {
        self.fail_drain.store(true, Ordering::Release);
    }
}

impl Drop for Notifications {
    fn drop(&mut self) {
        self.target.deactivate();
        self.stopping.store(true, Ordering::Release);
        self.coverage.wake.signal();
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
#[path = "../tests/devices/linux.rs"]
pub(crate) mod tests;
