use std::ffi::{CStr, CString};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
#[cfg(test)]
use std::sync::Arc;
#[cfg(test)]
use std::sync::atomic::{AtomicBool, Ordering};

const WATCH_MASK: u32 = libc::IN_CREATE
    | libc::IN_DELETE
    | libc::IN_ATTRIB
    | libc::IN_MOVED_TO
    | libc::IN_MOVED_FROM
    | libc::IN_DELETE_SELF
    | libc::IN_MOVE_SELF;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WatchKind {
    AllEvents,
    AudioSockets,
}

#[derive(Clone, Debug)]
pub(crate) struct WatchSpec {
    pub(crate) target: PathBuf,
    pub(crate) kind: WatchKind,
    wd: Option<libc::c_int>,
    watching_parent: bool,
}

impl WatchSpec {
    pub(crate) fn new(target: PathBuf, kind: WatchKind) -> Self {
        Self {
            target,
            kind,
            wd: None,
            watching_parent: false,
        }
    }
}

pub(super) struct InotifySet {
    fd: OwnedFd,
    specs: Vec<WatchSpec>,
    #[cfg(test)]
    pub(super) fail_drain: Arc<AtomicBool>,
}

impl InotifySet {
    pub(super) fn new(specs: Vec<WatchSpec>) -> Result<Self, String> {
        // SAFETY: `inotify_init1` takes scalar flags and returns a new owned fd or -1.
        let raw = unsafe { libc::inotify_init1(libc::IN_CLOEXEC | libc::IN_NONBLOCK) };
        if raw < 0 {
            return Err(format!("Linux audio inotify failed: {}", io::Error::last_os_error()));
        }
        // SAFETY: `raw` is a fresh file descriptor returned by `inotify_init1`.
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };
        let mut set = Self {
            fd,
            specs,
            #[cfg(test)]
            fail_drain: Arc::new(AtomicBool::new(false)),
        };
        let _ = set.attach_missing();
        Ok(set)
    }

    pub(super) fn as_raw_fd(&self) -> RawFd {
        self.fd.as_raw_fd()
    }

    pub(super) fn all_watched(&self) -> bool {
        !self.specs.is_empty() && self.specs.iter().all(|spec| spec.wd.is_some())
    }

    fn add_watch(fd: RawFd, path: &Path) -> Option<libc::c_int> {
        let c_path = CString::new(path.as_os_str().as_bytes()).ok()?;
        // SAFETY: `fd` is a valid inotify descriptor and `c_path` is NUL-terminated.
        let wd = unsafe { libc::inotify_add_watch(fd, c_path.as_ptr(), WATCH_MASK) };
        (wd >= 0).then_some(wd)
    }

    fn release_unused_wd(&self, candidate: Option<libc::c_int>) {
        let Some(wd) = candidate else {
            return;
        };
        if !self.specs.iter().any(|spec| spec.wd == Some(wd)) {
            // SAFETY: `self.fd` is a valid inotify descriptor and `wd` is no longer referenced.
            let _ = unsafe { libc::inotify_rm_watch(self.fd.as_raw_fd(), wd) };
        }
    }

    fn reattach_all(&mut self) -> (bool, bool) {
        let old_wds: Vec<Option<libc::c_int>> = self.specs.iter().map(|spec| spec.wd).collect();
        for spec in &mut self.specs {
            spec.wd = None;
            spec.watching_parent = false;
        }
        let outcome = self.attach_missing();
        for old in old_wds {
            self.release_unused_wd(old);
        }
        outcome
    }

    pub(super) fn attach_missing(&mut self) -> (bool, bool) {
        let fd = self.fd.as_raw_fd();
        let mut promoted = false;
        let mut socket_promoted = false;
        for index in 0..self.specs.len() {
            if self.specs[index].wd.is_some() && !self.specs[index].watching_parent {
                continue;
            }
            let old_wd = self.specs[index].wd;
            let was_parent = self.specs[index].watching_parent;
            let target = self.specs[index].target.clone();
            if target.is_dir() {
                if let Some(wd) = Self::add_watch(fd, &target) {
                    if was_parent {
                        promoted = true;
                        socket_promoted = true;
                    }
                    self.specs[index].wd = Some(wd);
                    self.specs[index].watching_parent = false;
                    self.release_unused_wd(old_wd);
                    continue;
                }
                if target.is_dir() {
                    self.specs[index].wd = None;
                    self.specs[index].watching_parent = false;
                    self.release_unused_wd(old_wd);
                    continue;
                }
            }
            let Some(ancestor) = target.ancestors().skip(1).find(|dir| dir.is_dir()) else {
                self.specs[index].wd = None;
                self.specs[index].watching_parent = false;
                self.release_unused_wd(old_wd);
                continue;
            };
            let Some(parent_wd) = Self::add_watch(fd, ancestor) else {
                self.specs[index].wd = None;
                self.specs[index].watching_parent = false;
                self.release_unused_wd(old_wd);
                continue;
            };
            self.specs[index].wd = Some(parent_wd);
            self.specs[index].watching_parent = true;
            // Re-check `target` now that `ancestor` is watched so a directory created
            // between the initial `is_dir()` check and `add_watch(ancestor)` is never missed.
            if target.is_dir() {
                if let Some(target_wd) = Self::add_watch(fd, &target) {
                    promoted = true;
                    socket_promoted = true;
                    self.specs[index].wd = Some(target_wd);
                    self.specs[index].watching_parent = false;
                } else if target.is_dir() {
                    self.specs[index].wd = None;
                    self.specs[index].watching_parent = false;
                }
            }
            self.release_unused_wd(old_wd);
            if self.specs[index].wd != Some(parent_wd) {
                self.release_unused_wd(Some(parent_wd));
            }
        }
        (promoted, socket_promoted)
    }

    pub(super) fn drain(&mut self) -> Result<(bool, bool), io::Error> {
        #[cfg(test)]
        if self.fail_drain.load(Ordering::Acquire) {
            return Err(io::Error::from_raw_os_error(libc::EIO));
        }
        let mut buf = [0u8; 4096];
        let mut relevant = false;
        let mut socket_changed = false;
        let mut reconcile = false;
        let mut overflowed = false;
        loop {
            // SAFETY: `self.fd` is non-blocking and `buf` is writable for `buf.len()` bytes.
            let n = unsafe { libc::read(self.fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
            if n < 0 {
                let err = io::Error::last_os_error();
                if err.kind() == io::ErrorKind::WouldBlock {
                    break;
                }
                if err.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(err);
            }
            if n == 0 {
                break;
            }
            let (batch_rel, batch_sock, batch_rec, batch_ovf) = self.parse_batch(&buf[..n as usize]);
            relevant |= batch_rel;
            socket_changed |= batch_sock;
            reconcile |= batch_rec;
            overflowed |= batch_ovf;
        }
        if overflowed {
            let (promoted, socket_promoted) = self.reattach_all();
            relevant |= promoted;
            socket_changed |= socket_promoted;
        } else if reconcile || self.specs.iter().any(|spec| spec.wd.is_none()) {
            let (promoted, socket_promoted) = self.attach_missing();
            relevant |= promoted;
            socket_changed |= socket_promoted;
        }
        Ok((relevant, socket_changed))
    }

    fn parse_batch(&mut self, bytes: &[u8]) -> (bool, bool, bool, bool) {
        let header_size = std::mem::size_of::<libc::inotify_event>();
        let mut offset = 0usize;
        let mut relevant = false;
        let mut socket_changed = false;
        let mut reconcile = false;
        let mut overflowed = false;
        while offset + header_size <= bytes.len() {
            // SAFETY: bounds checked above; `read_unaligned` does not assume buffer alignment.
            let event = unsafe { std::ptr::read_unaligned(bytes[offset..].as_ptr().cast::<libc::inotify_event>()) };
            let name_start = offset + header_size;
            let name_end = name_start.saturating_add(event.len as usize);
            if name_end > bytes.len() {
                break;
            }
            let name = (event.len > 0)
                .then(|| CStr::from_bytes_until_nul(&bytes[name_start..name_end]).ok())
                .flatten()
                .and_then(|cstr| cstr.to_str().ok());
            if (event.mask & libc::IN_Q_OVERFLOW) != 0 {
                overflowed = true;
            }
            let (rel, sock, rec) = self.classify_event(event.wd, event.mask, name);
            relevant |= rel;
            socket_changed |= sock;
            reconcile |= rec;
            offset = name_end;
        }
        (relevant, socket_changed, reconcile, overflowed)
    }

    pub(crate) fn classify_event(&mut self, wd: libc::c_int, mask: u32, name: Option<&str>) -> (bool, bool, bool) {
        if (mask & libc::IN_Q_OVERFLOW) != 0 {
            for spec in &mut self.specs {
                spec.wd = None;
                spec.watching_parent = false;
            }
            return (true, true, true);
        }
        let mut relevant = false;
        let mut socket_changed = false;
        let mut reconcile = false;
        let invalidated = (mask & (libc::IN_IGNORED | libc::IN_DELETE_SELF | libc::IN_MOVE_SELF)) != 0;
        for spec in &mut self.specs {
            if spec.wd != Some(wd) {
                continue;
            }
            if invalidated {
                if !spec.watching_parent {
                    relevant = true;
                    socket_changed = true;
                }
                spec.wd = None;
                spec.watching_parent = false;
                reconcile = true;
                continue;
            }
            if spec.watching_parent {
                reconcile = true;
                if spec.target.exists() {
                    relevant = true;
                    socket_changed = true;
                }
                continue;
            }
            match spec.kind {
                WatchKind::AllEvents => {
                    relevant = true;
                    socket_changed = true;
                }
                WatchKind::AudioSockets => {
                    if name.is_some_and(is_audio_socket_name) {
                        relevant = true;
                        socket_changed = true;
                        reconcile = true;
                    }
                }
            }
        }
        (relevant, socket_changed, reconcile)
    }
}

fn is_audio_socket_name(name: &str) -> bool {
    if name == "pulse" || name == "native" || name.starts_with("pipewire-") {
        return true;
    }
    if let Ok(remote) = std::env::var("PIPEWIRE_REMOTE")
        && Path::new(&remote).file_name().and_then(|s| s.to_str()) == Some(name)
    {
        return true;
    }
    if let Ok(server) = std::env::var("PULSE_SERVER")
        && let Some(unix_path) = server.strip_prefix("unix:")
        && Path::new(unix_path).file_name().and_then(|s| s.to_str()) == Some(name)
    {
        return true;
    }
    false
}

pub(super) fn default_watch_specs() -> Vec<WatchSpec> {
    let mut specs = vec![WatchSpec::new(PathBuf::from("/dev/snd"), WatchKind::AllEvents)];
    let mut push_unique = |path: PathBuf, kind: WatchKind| {
        if !specs.iter().any(|item| item.target == path && item.kind == kind) {
            specs.push(WatchSpec::new(path, kind));
        }
    };
    if let Ok(dir) = std::env::var("PIPEWIRE_RUNTIME_DIR") {
        push_unique(PathBuf::from(dir), WatchKind::AudioSockets);
    }
    if let Ok(dir) = std::env::var("PULSE_RUNTIME_PATH") {
        let base = PathBuf::from(dir);
        push_unique(base.join("pulse"), WatchKind::AllEvents);
        push_unique(base, WatchKind::AudioSockets);
    }
    if let Ok(server) = std::env::var("PULSE_SERVER")
        && let Some(unix_path) = server.strip_prefix("unix:")
        && let Some(parent) = Path::new(unix_path).parent()
    {
        push_unique(parent.to_path_buf(), WatchKind::AudioSockets);
    }
    if let Ok(dir) = std::env::var("XDG_RUNTIME_DIR") {
        let base = PathBuf::from(dir);
        push_unique(base.join("pulse"), WatchKind::AllEvents);
        push_unique(base, WatchKind::AudioSockets);
    }
    specs
}
