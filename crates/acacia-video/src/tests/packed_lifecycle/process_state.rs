use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

// The asset runtime fetches through `spawn_blocking`, and tokio keeps an idle
// blocking thread alive for 10 s after its last task. A fetch just before
// shutdown therefore leaves one thread for up to 10 s, so the deadline must
// outlast that keep-alive; a leaked thread never exits and still fails.
const RESTORE_DEADLINE: Duration = Duration::from_secs(20);

#[derive(Debug)]
pub(super) struct ProcessBaseline {
    threads: usize,
    package_handles: Vec<PathBuf>,
    package_files: BTreeMap<PathBuf, u64>,
}

impl ProcessBaseline {
    pub(super) fn capture(data_dir: &Path) -> Self {
        Self {
            threads: thread_count(),
            package_handles: package_open_handles(data_dir),
            package_files: package_inventory(data_dir),
        }
    }

    pub(super) fn assert_playback_worker_started(&self) {
        let threads = thread_count();
        assert!(
            threads > self.threads,
            "video presented a frame without a measurable worker thread: idle={}, playback={threads}",
            self.threads
        );
    }

    pub(super) fn assert_restored(&self, data_dir: &Path, boundary: &str) {
        let deadline = Instant::now() + RESTORE_DEADLINE;
        loop {
            let threads = thread_count();
            let package_handles = package_open_handles(data_dir);
            if threads == self.threads && package_handles == self.package_handles {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "{boundary} left process state behind: threads before={}, after={threads}; package handles before={:?}, after={package_handles:?}",
                self.threads,
                self.package_handles
            );
            std::thread::yield_now();
        }

        let package_files = package_inventory(data_dir);
        assert_eq!(
            package_files, self.package_files,
            "{boundary} created, removed, or changed a file in the built package"
        );
    }
}

fn package_inventory(root: &Path) -> BTreeMap<PathBuf, u64> {
    let mut inventory = BTreeMap::new();
    collect_files(root, root, &mut inventory);
    inventory
}

fn collect_files(root: &Path, directory: &Path, inventory: &mut BTreeMap<PathBuf, u64>) {
    let entries = fs::read_dir(directory)
        .unwrap_or_else(|error| panic!("read package directory {}: {error}", directory.display()));
    for entry in entries {
        let entry = entry.expect("read package directory entry");
        let path = entry.path();
        let file_type = entry
            .file_type()
            .unwrap_or_else(|error| panic!("read package entry type {}: {error}", path.display()));
        if file_type.is_dir() {
            collect_files(root, &path, inventory);
        } else if file_type.is_file() {
            let size = entry
                .metadata()
                .unwrap_or_else(|error| panic!("read package metadata {}: {error}", path.display()))
                .len();
            let relative = path
                .strip_prefix(root)
                .expect("collected package path stays beneath package root")
                .to_path_buf();
            inventory.insert(relative, size);
        }
    }
}

#[cfg(target_os = "linux")]
fn thread_count() -> usize {
    fs::read_dir("/proc/self/task")
        .expect("read /proc/self/task for video shutdown")
        .count()
}

#[cfg(target_os = "macos")]
fn thread_count() -> usize {
    let mut task = std::mem::MaybeUninit::<libc::proc_taskinfo>::uninit();
    let size = libc::c_int::try_from(std::mem::size_of::<libc::proc_taskinfo>())
        .expect("macOS task info size fits c_int");
    // SAFETY: `task` is a local `proc_taskinfo` slot, so the pointer is aligned
    // and writable for exactly `size` bytes, the length passed; getpid reads
    // no memory.
    let observed = unsafe {
        libc::proc_pidinfo(
            libc::getpid(),
            libc::PROC_PIDTASKINFO,
            0,
            task.as_mut_ptr().cast(),
            size,
        )
    };
    assert_eq!(
        observed,
        size,
        "inspect macOS thread count: {}",
        std::io::Error::last_os_error()
    );
    // SAFETY: the assert saw proc_pidinfo write all `size` bytes of the slot,
    // so every field of the `proc_taskinfo` is initialized.
    usize::try_from(unsafe { task.assume_init() }.pti_threadnum)
        .expect("macOS reported a nonnegative thread count")
}

#[cfg(target_os = "windows")]
fn thread_count() -> usize {
    const TH32CS_SNAPTHREAD: u32 = 0x0000_0004;
    // SAFETY: the snapshot API takes flags and a process ID, with no pointers.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
    assert_ne!(
        snapshot,
        INVALID_HANDLE_VALUE,
        "create Windows thread snapshot: {}",
        std::io::Error::last_os_error()
    );
    let mut entry = ThreadEntry32 {
        size: u32::try_from(std::mem::size_of::<ThreadEntry32>())
            .expect("Windows thread entry size fits u32"),
        _usage: 0,
        _thread_id: 0,
        owner_process_id: 0,
        _base_priority: 0,
        _priority_delta: 0,
        _flags: 0,
    };
    let process_id = std::process::id();
    let mut count = 0;
    // SAFETY: snapshot is valid and entry is writable with its size initialized.
    let mut present = unsafe { Thread32First(snapshot, &mut entry) };
    while present != 0 {
        if entry.owner_process_id == process_id {
            count += 1;
        }
        // SAFETY: the snapshot remains open and entry remains writable.
        present = unsafe { Thread32Next(snapshot, &mut entry) };
    }
    // SAFETY: this function owns the valid snapshot and closes it exactly once.
    let closed = unsafe { CloseHandle(snapshot) };
    assert_ne!(
        closed,
        0,
        "close Windows thread snapshot: {}",
        std::io::Error::last_os_error()
    );
    count
}

#[cfg(target_os = "windows")]
#[test]
fn windows_thread_snapshot_includes_a_live_worker() {
    let (ready, started) = std::sync::mpsc::channel();
    let (release, stopped) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        ready.send(()).unwrap();
        stopped
            .recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
    });
    started
        .recv_timeout(std::time::Duration::from_secs(5))
        .unwrap();
    let count = thread_count();
    release.send(()).unwrap();
    worker.join().unwrap();
    assert!(
        count >= 2,
        "snapshot missed this test or its live worker: {count}"
    );
}

#[cfg(target_os = "linux")]
fn package_open_handles(root: &Path) -> Vec<PathBuf> {
    let root = root
        .canonicalize()
        .unwrap_or_else(|error| panic!("canonicalize package root {}: {error}", root.display()));
    let entries = fs::read_dir("/proc/self/fd").expect("read /proc/self/fd for video shutdown");
    let mut paths = entries
        .filter_map(Result::ok)
        .filter_map(|entry| fs::read_link(entry.path()).ok())
        .filter(|path| path.starts_with(&root))
        .collect::<Vec<_>>();
    paths.sort();
    paths
}

#[cfg(target_os = "macos")]
fn package_open_handles(root: &Path) -> Vec<PathBuf> {
    use std::os::unix::ffi::OsStrExt as _;

    const PROC_PIDFDVNODEPATHINFO: libc::c_int = 2;
    // SAFETY: getpid takes no arguments, touches no memory and cannot fail.
    let pid = unsafe { libc::getpid() };
    let required =
        // SAFETY: a null buffer with size 0 asks only for the byte count, so
        // the call writes no memory.
        unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDLISTFDS, 0, std::ptr::null_mut(), 0) };
    assert!(
        required > 0,
        "size macOS descriptor list: {}",
        std::io::Error::last_os_error()
    );
    let entry_size = std::mem::size_of::<libc::proc_fdinfo>();
    let capacity = usize::try_from(required)
        .expect("macOS descriptor bytes are nonnegative")
        .div_ceil(entry_size)
        .saturating_add(16);
    let mut entries = Vec::<std::mem::MaybeUninit<libc::proc_fdinfo>>::with_capacity(capacity);
    entries.resize_with(capacity, std::mem::MaybeUninit::uninit);
    let buffer_size = libc::c_int::try_from(capacity.saturating_mul(entry_size))
        .expect("macOS descriptor buffer fits c_int");
    // SAFETY: `entries` holds `capacity` aligned `proc_fdinfo` slots, which is
    // the `buffer_size` bytes passed, and nothing else borrows the Vec.
    let observed = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDLISTFDS,
            0,
            entries.as_mut_ptr().cast(),
            buffer_size,
        )
    };
    assert!(
        observed >= 0,
        "read macOS descriptor list: {}",
        std::io::Error::last_os_error()
    );
    let count =
        usize::try_from(observed).expect("macOS descriptor bytes are nonnegative") / entry_size;
    let root = root
        .canonicalize()
        .unwrap_or_else(|error| panic!("canonicalize package root {}: {error}", root.display()));
    let vnode_size = libc::c_int::try_from(std::mem::size_of::<VnodeFdInfoWithPath>())
        .expect("macOS vnode info size fits c_int");
    let mut paths = Vec::new();
    for entry in &entries[..count] {
        // SAFETY: the kernel wrote `observed` bytes, so the first `count` whole
        // `proc_fdinfo` slots it filled are initialized.
        let entry = unsafe { entry.assume_init_ref() };
        if entry.proc_fdtype != libc::PROX_FDTYPE_VNODE as u32 {
            continue;
        }
        let mut vnode = std::mem::MaybeUninit::<VnodeFdInfoWithPath>::uninit();
        // SAFETY: `vnode` is a local `VnodeFdInfoWithPath` slot, laid out as the
        // kernel's `vnode_fdinfowithpath`, so the pointer is aligned and
        // writable for exactly `vnode_size` bytes, the length passed.
        let vnode_bytes = unsafe {
            libc::proc_pidfdinfo(
                pid,
                entry.proc_fd,
                PROC_PIDFDVNODEPATHINFO,
                vnode.as_mut_ptr().cast(),
                vnode_size,
            )
        };
        if vnode_bytes != vnode_size {
            continue;
        }
        // SAFETY: the check above saw proc_pidfdinfo write all `vnode_size`
        // bytes, so every field of the slot is initialized.
        let vnode = unsafe { vnode.assume_init_ref() };
        let path_ptr = vnode.path.vip_path.as_ptr().cast::<libc::c_char>();
        // SAFETY: the kernel writes `vip_path` as a NUL-terminated path inside
        // its MAXPATHLEN bytes, and `vnode` stays borrowed while `bytes` lives.
        let bytes = unsafe { std::ffi::CStr::from_ptr(path_ptr) }.to_bytes();
        let path = Path::new(std::ffi::OsStr::from_bytes(bytes)).to_path_buf();
        if path.starts_with(&root) {
            paths.push(path);
        }
    }
    paths.sort();
    paths
}

#[cfg(target_os = "windows")]
fn package_open_handles(root: &Path) -> Vec<PathBuf> {
    use std::os::windows::fs::OpenOptionsExt as _;

    let mut blocked = Vec::new();
    for relative in package_inventory(root).keys() {
        let path = root.join(relative);
        if fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .is_err()
        {
            blocked.push(path);
        }
    }
    blocked
}

#[cfg(target_os = "macos")]
#[repr(C)]
struct ProcFileInfo {
    _open_flags: u32,
    _status: u32,
    _offset: libc::off_t,
    _file_type: i32,
    _guard_flags: u32,
}

#[cfg(target_os = "macos")]
#[repr(C)]
struct VnodeFdInfoWithPath {
    _file: ProcFileInfo,
    path: libc::vnode_info_path,
}

#[cfg(target_os = "windows")]
type WindowsHandle = *mut std::ffi::c_void;

#[cfg(target_os = "windows")]
const INVALID_HANDLE_VALUE: WindowsHandle = -1_isize as WindowsHandle;

#[cfg(target_os = "windows")]
#[repr(C)]
struct ThreadEntry32 {
    size: u32,
    _usage: u32,
    _thread_id: u32,
    owner_process_id: u32,
    _base_priority: i32,
    _priority_delta: i32,
    _flags: u32,
}

#[cfg(target_os = "windows")]
#[link(name = "kernel32")]
#[allow(non_snake_case)]
unsafe extern "system" {
    fn CreateToolhelp32Snapshot(flags: u32, process_id: u32) -> WindowsHandle;
    fn Thread32First(snapshot: WindowsHandle, entry: *mut ThreadEntry32) -> i32;
    fn Thread32Next(snapshot: WindowsHandle, entry: *mut ThreadEntry32) -> i32;
    fn CloseHandle(object: WindowsHandle) -> i32;
}
