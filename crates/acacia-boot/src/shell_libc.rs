use alloc::ffi::CString;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::alloc::{GlobalAlloc, Layout};
use core::ffi::{CStr, c_char, c_int, c_void};
use core::fmt::{self, Write};
use core::panic::PanicInfo;
use core::ptr;
use core::time::Duration;

use crate::{TickStatus, run_headless_once, run_ticks};

const DEFAULT_DELTA_NS: u64 = 16_666_667;
const MESSAGE_CAPACITY: usize = 512;
const EX_USAGE: c_int = 64;
const EX_NOINPUT: c_int = 66;
const EX_SOFTWARE: c_int = 70;

pub struct LibcAllocator;

// SAFETY: every allocation uses libc storage with the requested size and alignment.
unsafe impl GlobalAlloc for LibcAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if layout.align() <= 16 {
            // SAFETY: malloc accepts every layout size and returns suitably aligned storage here.
            return unsafe { libc::malloc(layout.size()) }.cast();
        }

        let mut allocation = ptr::null_mut();
        // SAFETY: Layout alignments are powers of two and alignments above 16 exceed pointer size.
        let result =
            unsafe { libc::posix_memalign(&mut allocation, layout.align(), layout.size()) };
        if result == 0 {
            allocation.cast()
        } else {
            ptr::null_mut()
        }
    }

    unsafe fn dealloc(&self, allocation: *mut u8, _layout: Layout) {
        // SAFETY: allocation came from malloc or posix_memalign and has not been freed yet.
        unsafe { libc::free(allocation.cast()) };
    }
}

pub fn write_stderr(mut bytes: &[u8]) {
    while !bytes.is_empty() {
        // SAFETY: bytes names readable storage for the duration of this write call.
        let written = unsafe {
            libc::write(
                libc::STDERR_FILENO,
                bytes.as_ptr().cast::<c_void>(),
                bytes.len(),
            )
        };
        if written <= 0 {
            return;
        }
        bytes = &bytes[written as usize..];
    }
}

pub fn panic_abort(info: &PanicInfo<'_>) -> ! {
    let mut message = MessageBuffer::new();
    let _ = writeln!(&mut message, "panic: {info}");
    write_stderr(message.as_bytes());
    // SAFETY: abort terminates the process without returning.
    unsafe { libc::abort() }
}

pub fn read_file(path: &CStr) -> Option<Vec<u8>> {
    // SAFETY: path is NUL-terminated and O_RDONLY requires no variadic mode argument.
    let descriptor = unsafe { libc::open(path.as_ptr(), libc::O_RDONLY) };
    if descriptor < 0 {
        return None;
    }
    let descriptor = FileDescriptor(descriptor);

    // SAFETY: zero is a valid initial bit pattern for libc::stat before fstat fills it.
    let mut metadata: libc::stat = unsafe { core::mem::zeroed() };
    // SAFETY: descriptor is open and metadata points to writable stat storage.
    if unsafe { libc::fstat(descriptor.0, &mut metadata) } != 0 {
        return None;
    }

    let capacity = usize::try_from(metadata.st_size.max(0)).ok()?;
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(capacity).ok()?;
    let mut chunk = [0u8; 8 * 1024];
    loop {
        // SAFETY: descriptor is open and chunk is writable for its full length.
        let count = unsafe {
            libc::read(
                descriptor.0,
                chunk.as_mut_ptr().cast::<c_void>(),
                chunk.len(),
            )
        };
        if count > 0 {
            bytes.extend_from_slice(&chunk[..count as usize]);
        } else if count == 0 {
            return Some(bytes);
        } else if !last_error_was_interrupted() {
            return None;
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ShellArgs {
    pub ticks: Option<u32>,
    pub delta_ns: u64,
    pub data_dir: Option<String>,
    pub seed: [u8; 16],
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ParseArgsError {
    InvalidArgv,
    InvalidUtf8,
    MissingValue(&'static str),
    InvalidValue(&'static str),
    UnknownArgument(String),
}

impl fmt::Display for ParseArgsError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidArgv => formatter.write_str("invalid process argument vector"),
            Self::InvalidUtf8 => formatter.write_str("process arguments must be valid UTF-8"),
            Self::MissingValue(option) => write!(formatter, "missing value for {option}"),
            Self::InvalidValue(option) => write!(formatter, "invalid value for {option}"),
            Self::UnknownArgument(argument) => write!(formatter, "unknown argument: {argument}"),
        }
    }
}

/// Parses the process arguments into the shell options.
///
/// # Safety
///
/// `argv` must be the C runtime's argument vector for `argc`: null, or `argc`
/// readable pointers that are each null or point at a NUL-terminated string,
/// all valid and unmodified for the call.
pub unsafe fn parse_args(
    argc: c_int,
    argv: *const *const c_char,
) -> Result<ShellArgs, ParseArgsError> {
    // SAFETY: parse_args has the same argc/argv contract as Argv::new.
    let argv = unsafe { Argv::new(argc, argv) }?;
    parse_argv(&argv)
}

fn parse_argv(argv: &Argv<'_>) -> Result<ShellArgs, ParseArgsError> {
    let mut parsed = ShellArgs {
        ticks: None,
        delta_ns: DEFAULT_DELTA_NS,
        data_dir: None,
        seed: seed_from_env_or_clock(),
    };
    let mut index = 1usize;
    while index < argv.len() {
        let option = argv.string(index)?;
        index += 1;
        match option.as_str() {
            "--ticks" => {
                let value = next_value(argv, &mut index, "--ticks")?;
                parsed.ticks = Some(
                    value
                        .parse()
                        .map_err(|_| ParseArgsError::InvalidValue("--ticks"))?,
                );
            }
            "--delta-ns" => {
                let value = next_value(argv, &mut index, "--delta-ns")?;
                parsed.delta_ns = value
                    .parse()
                    .map_err(|_| ParseArgsError::InvalidValue("--delta-ns"))?;
            }
            "--data-dir" => {
                parsed.data_dir = Some(next_value(argv, &mut index, "--data-dir")?);
            }
            "--seed" => {
                let value = next_value(argv, &mut index, "--seed")?;
                parsed.seed = parse_seed(&value).ok_or(ParseArgsError::InvalidValue("--seed"))?;
            }
            _ => return Err(ParseArgsError::UnknownArgument(option)),
        }
    }
    Ok(parsed)
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ShellEnv {
    pub data_dir: Option<String>,
}

impl ShellEnv {
    pub fn from_process() -> Self {
        Self {
            data_dir: environment_value(b"ACACIA_DATA_DIR\0"),
        }
    }
}

pub fn locate_content_image(args: &ShellArgs, env: &ShellEnv, argv0: &CStr) -> Option<String> {
    if let Some(path) = args
        .data_dir
        .as_deref()
        .map(|directory| join_path(directory, "content.image"))
        .filter(|path| path_exists(path))
    {
        return Some(path);
    }
    if let Some(path) = env
        .data_dir
        .as_deref()
        .map(|directory| join_path(directory, "content.image"))
        .filter(|path| path_exists(path))
    {
        return Some(path);
    }

    if let Ok(executable) = argv0.to_str() {
        let directory = dirname(executable);
        let beside_executable = join_path(directory, "data/content.image");
        if path_exists(&beside_executable) {
            return Some(beside_executable);
        }
        let bundle_resources = join_path(directory, "../Resources/data/content.image");
        if path_exists(&bundle_resources) {
            return Some(bundle_resources);
        }
    }

    let working_directory = "./data/content.image".to_string();
    path_exists(&working_directory).then_some(working_directory)
}

pub fn seed_from_env_or_clock() -> [u8; 16] {
    if let Some(seed) = environment_value(b"ACACIA_SEED\0").and_then(|value| parse_seed(&value)) {
        return seed;
    }

    let mut now = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: now points to writable timespec storage.
    let _ = unsafe { libc::clock_gettime(libc::CLOCK_REALTIME, &mut now) };
    // SAFETY: getpid has no preconditions.
    let process = unsafe { libc::getpid() } as u64;
    let mut state = (now.tv_sec as u64).rotate_left(17)
        ^ (now.tv_nsec as u64).rotate_left(41)
        ^ process.rotate_left(7);
    let first = splitmix64(&mut state).to_le_bytes();
    let second = splitmix64(&mut state).to_le_bytes();
    let mut seed = [0u8; 16];
    seed[..8].copy_from_slice(&first);
    seed[8..].copy_from_slice(&second);
    seed
}

/// Runs the desktop shell: parses the arguments, loads the content image and
/// boots it, returning the process exit code.
///
/// # Safety
///
/// `argv` must be the C runtime's argument vector for `argc`: null, or `argc`
/// readable pointers that are each null or point at a NUL-terminated string,
/// all valid and unmodified for the call.
pub unsafe fn run(argc: c_int, argv: *const *const c_char) -> c_int {
    // SAFETY: run has the same argc/argv contract as Argv::new.
    let parsed =
        unsafe { Argv::new(argc, argv) }.and_then(|argv| Ok((parse_argv(&argv)?, argv.cstr(0)?)));
    let (args, argv0) = match parsed {
        Ok(parsed) => parsed,
        Err(error) => {
            report("acacia-boot: ", &error);
            return EX_USAGE;
        }
    };
    let env = ShellEnv::from_process();
    let Some(image_path) = locate_content_image(&args, &env, argv0) else {
        write_stderr(b"acacia-boot: content.image was not found\n");
        return EX_NOINPUT;
    };
    let Ok(image_path_c) = CString::new(image_path.as_bytes()) else {
        write_stderr(b"acacia-boot: content image path contains a NUL byte\n");
        return EX_NOINPUT;
    };
    let Some(image) = read_file(&image_path_c) else {
        write_stderr(b"acacia-boot: content.image could not be read\n");
        return EX_NOINPUT;
    };

    let result = match args.ticks {
        None => run_headless_once(&image, args.seed),
        Some(ticks) => run_ticks(
            &image,
            args.seed,
            ticks as usize,
            Duration::from_nanos(args.delta_ns),
        )
        .map(|status| match status {
            TickStatus::Running => 0,
            TickStatus::Exit(code) => code,
        }),
    };
    match result {
        Ok(code) => code,
        Err(error) => {
            report("acacia-boot: ", &error);
            EX_SOFTWARE
        }
    }
}

struct FileDescriptor(c_int);

impl Drop for FileDescriptor {
    fn drop(&mut self) {
        // SAFETY: this descriptor is open and owned by this guard.
        let _ = unsafe { libc::close(self.0) };
    }
}

struct MessageBuffer {
    bytes: [u8; MESSAGE_CAPACITY],
    len: usize,
}

impl MessageBuffer {
    const fn new() -> Self {
        Self {
            bytes: [0; MESSAGE_CAPACITY],
            len: 0,
        }
    }

    fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

impl Write for MessageBuffer {
    fn write_str(&mut self, value: &str) -> fmt::Result {
        let count = value.len().min(MESSAGE_CAPACITY - self.len);
        self.bytes[self.len..self.len + count].copy_from_slice(&value.as_bytes()[..count]);
        self.len += count;
        Ok(())
    }
}

fn report(prefix: &str, error: &impl fmt::Display) {
    let mut message = MessageBuffer::new();
    let _ = writeln!(&mut message, "{prefix}{error}");
    write_stderr(message.as_bytes());
}

fn next_value(
    argv: &Argv<'_>,
    index: &mut usize,
    option: &'static str,
) -> Result<String, ParseArgsError> {
    if *index >= argv.len() {
        return Err(ParseArgsError::MissingValue(option));
    }
    let value = argv.string(*index)?;
    *index += 1;
    Ok(value)
}

/// The C runtime's argument vector, cut to its first `argc` entries.
///
/// Every read goes through the slice, so none can pass `argc`, and every
/// string it hands out borrows for `'a`, the lifetime `Argv::new` was given.
struct Argv<'a> {
    entries: &'a [*const c_char],
}

impl<'a> Argv<'a> {
    /// # Safety
    ///
    /// A non-null `argv` must name `argc` readable pointers, each null or
    /// pointing at a NUL-terminated string, and the pointers and strings must
    /// stay valid and unmodified for `'a`.
    unsafe fn new(argc: c_int, argv: *const *const c_char) -> Result<Self, ParseArgsError> {
        let len = usize::try_from(argc).map_err(|_| ParseArgsError::InvalidArgv)?;
        if len == 0 || argv.is_null() {
            return Err(ParseArgsError::InvalidArgv);
        }
        // SAFETY: the caller promises argc readable, unmodified pointers at the
        // non-null argv for 'a.
        let entries = unsafe { core::slice::from_raw_parts(argv, len) };
        Ok(Self { entries })
    }

    fn len(&self) -> usize {
        self.entries.len()
    }

    fn cstr(&self, index: usize) -> Result<&'a CStr, ParseArgsError> {
        let argument = *self.entries.get(index).ok_or(ParseArgsError::InvalidArgv)?;
        if argument.is_null() {
            return Err(ParseArgsError::InvalidArgv);
        }
        // SAFETY: Argv::new's caller promised every non-null entry points at a
        // NUL-terminated string that stays valid and unmodified for 'a.
        Ok(unsafe { CStr::from_ptr(argument) })
    }

    fn string(&self, index: usize) -> Result<String, ParseArgsError> {
        self.cstr(index)?
            .to_str()
            .map(str::to_string)
            .map_err(|_| ParseArgsError::InvalidUtf8)
    }
}

fn parse_seed(value: &str) -> Option<[u8; 16]> {
    if value.len() != 32 {
        return None;
    }
    let mut seed = [0u8; 16];
    for (index, byte) in seed.iter_mut().enumerate() {
        let high = hex_nibble(value.as_bytes()[index * 2])?;
        let low = hex_nibble(value.as_bytes()[index * 2 + 1])?;
        *byte = (high << 4) | low;
    }
    Some(seed)
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn environment_value(name: &'static [u8]) -> Option<String> {
    // SAFETY: callers pass static NUL-terminated names and copy the result immediately.
    let value = unsafe { libc::getenv(name.as_ptr().cast::<c_char>()) };
    if value.is_null() {
        return None;
    }
    // SAFETY: getenv returns a NUL-terminated value valid until the environment changes.
    unsafe { CStr::from_ptr(value) }
        .to_str()
        .ok()
        .map(str::to_string)
}

fn join_path(directory: &str, suffix: &str) -> String {
    let mut path = String::with_capacity(directory.len() + suffix.len() + 1);
    path.push_str(directory);
    if !directory.ends_with('/') {
        path.push('/');
    }
    path.push_str(suffix);
    path
}

fn dirname(path: &str) -> &str {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return "/";
    }
    match trimmed.rfind('/') {
        Some(0) => "/",
        Some(index) => &trimmed[..index],
        None => ".",
    }
}

fn path_exists(path: &str) -> bool {
    let Ok(path) = CString::new(path.as_bytes()) else {
        return false;
    };
    // SAFETY: path is a valid NUL-terminated string and F_OK only tests existence.
    unsafe { libc::access(path.as_ptr(), libc::F_OK) == 0 }
}

fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut value = *state;
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    value ^ (value >> 31)
}

#[cfg(target_os = "linux")]
fn last_error_was_interrupted() -> bool {
    // SAFETY: libc exposes this thread's errno pointer.
    unsafe { *libc::__errno_location() == libc::EINTR }
}

#[cfg(target_os = "macos")]
fn last_error_was_interrupted() -> bool {
    // SAFETY: libc exposes this thread's errno pointer.
    unsafe { *libc::__error() == libc::EINTR }
}
