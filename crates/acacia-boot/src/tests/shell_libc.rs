use alloc::ffi::CString;
use alloc::string::ToString;
use alloc::vec::Vec;
use core::alloc::{GlobalAlloc, Layout};
use core::ffi::c_char;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use crate::shell_libc::{
    LibcAllocator, ParseArgsError, ShellArgs, ShellEnv, locate_content_image, parse_args, read_file,
};

#[test]
fn libc_allocator_round_trips() {
    let allocator = LibcAllocator;
    for layout in [
        Layout::from_size_align(37, 8).expect("small layout should be valid"),
        Layout::from_size_align(113, 64).expect("aligned layout should be valid"),
    ] {
        // SAFETY: the layout is valid and the returned allocation is checked before use.
        let allocation = unsafe { allocator.alloc(layout) };
        assert!(!allocation.is_null());
        assert_eq!((allocation as usize) % layout.align(), 0);
        // SAFETY: allocation names layout.size() writable bytes owned by this test.
        unsafe { allocation.write_bytes(0xa5, layout.size()) };
        // SAFETY: allocation came from this allocator with exactly this layout.
        unsafe { allocator.dealloc(allocation, layout) };
    }
}

#[test]
fn parse_args_reads_ticks_and_delta() {
    let (arguments, pointers) = arguments(&[
        "acacia-host",
        "--ticks",
        "17",
        "--delta-ns",
        "42000",
        "--data-dir",
        "/tmp/acacia-data",
        "--seed",
        "00112233445566778899aabbccddeeff",
    ]);
    // SAFETY: pointers holds arguments.len() pointers to the live CStrings in arguments.
    let parsed = unsafe { parse_args(arguments.len() as i32, pointers.as_ptr()) }
        .expect("valid desktop arguments should parse");
    assert_eq!(parsed.ticks, Some(17));
    assert_eq!(parsed.delta_ns, 42_000);
    assert_eq!(parsed.data_dir.as_deref(), Some("/tmp/acacia-data"));
    assert_eq!(
        parsed.seed,
        [
            0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd,
            0xee, 0xff,
        ]
    );
}

#[test]
fn parse_args_rejects_bad_seed() {
    let (arguments, pointers) =
        arguments(&["acacia-host", "--seed", "00112233445566778899aabbccddeefg"]);
    // SAFETY: pointers holds arguments.len() pointers to the live CStrings in arguments.
    let parsed = unsafe { parse_args(arguments.len() as i32, pointers.as_ptr()) };
    assert_eq!(parsed, Err(ParseArgsError::InvalidValue("--seed")));
}

#[test]
fn parse_args_reads_no_entry_past_argc() {
    let (_arguments, pointers) = arguments(&["acacia-host", "--ticks", "17"]);
    // SAFETY: the first two pointers name live CStrings, and argc 2 stops every
    // read before the third.
    let parsed = unsafe { parse_args(2, pointers.as_ptr()) };
    assert_eq!(parsed, Err(ParseArgsError::MissingValue("--ticks")));
}

#[test]
fn parse_args_rejects_an_empty_or_null_vector() {
    let (_arguments, pointers) = arguments(&["acacia-host"]);
    // SAFETY: argc 0 and a negative argc are rejected before any read.
    let (empty, negative) = unsafe {
        (
            parse_args(0, pointers.as_ptr()),
            parse_args(-1, pointers.as_ptr()),
        )
    };
    assert_eq!(empty, Err(ParseArgsError::InvalidArgv));
    assert_eq!(negative, Err(ParseArgsError::InvalidArgv));
    // SAFETY: a null argv is rejected before any read.
    let null = unsafe { parse_args(1, core::ptr::null()) };
    assert_eq!(null, Err(ParseArgsError::InvalidArgv));
}

#[test]
fn locate_content_image_prefers_flag_then_env_then_exe_dir() {
    let temporary = tempfile::tempdir().expect("temporary directory should be created");
    let flag_dir = temporary.path().join("flag");
    let env_dir = temporary.path().join("env");
    let executable_dir = temporary.path().join("bin");
    let executable_data = executable_dir.join("data");
    for directory in [&flag_dir, &env_dir, &executable_data] {
        fs::create_dir_all(directory).expect("fixture directory should be created");
    }
    let flag_image = flag_dir.join("content.image");
    let env_image = env_dir.join("content.image");
    let executable_image = executable_data.join("content.image");
    for image in [&flag_image, &env_image, &executable_image] {
        fs::write(image, b"image").expect("fixture image should be written");
    }

    let args = ShellArgs {
        ticks: None,
        delta_ns: 16_666_667,
        data_dir: Some(path_string(&flag_dir)),
        seed: [0; 16],
    };
    let env = ShellEnv {
        data_dir: Some(path_string(&env_dir)),
    };
    let argv0 = path_cstring(&executable_dir.join("acacia-host"));

    assert_eq!(
        locate_content_image(&args, &env, &argv0),
        Some(path_string(&flag_image))
    );
    fs::remove_file(&flag_image).expect("flag fixture should be removed");
    assert_eq!(
        locate_content_image(&args, &env, &argv0),
        Some(path_string(&env_image))
    );
    fs::remove_file(&env_image).expect("environment fixture should be removed");
    assert_eq!(
        locate_content_image(&args, &env, &argv0),
        Some(path_string(&executable_image))
    );
}

#[test]
fn read_file_reads_whole_file() {
    let temporary = tempfile::NamedTempFile::new().expect("temporary file should be created");
    let expected = b"acacia desktop shell content\nwith a second line";
    fs::write(temporary.path(), expected).expect("fixture content should be written");
    let path = path_cstring(temporary.path());
    assert_eq!(read_file(&path).as_deref(), Some(expected.as_slice()));
}

fn arguments(values: &[&str]) -> (Vec<CString>, Vec<*const c_char>) {
    let arguments: Vec<_> = values
        .iter()
        .map(|value| CString::new(*value).expect("argument should not contain a NUL byte"))
        .collect();
    let pointers = arguments.iter().map(|value| value.as_ptr()).collect();
    (arguments, pointers)
}

fn path_cstring(path: &Path) -> CString {
    CString::new(path.as_os_str().as_bytes()).expect("fixture path should not contain a NUL byte")
}

fn path_string(path: &Path) -> alloc::string::String {
    path.to_str()
        .expect("fixture path should be valid UTF-8")
        .to_string()
}
