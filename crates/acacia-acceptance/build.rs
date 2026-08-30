use std::{fmt::Write as _, io::Read as _};

use sha2::{Digest as _, Sha256};

fn main() {
    println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_OS");
    println!("cargo:rerun-if-env-changed=CARGO_CFG_TARGET_ENV");
    println!("cargo:rerun-if-env-changed=CARGO");
    println!("cargo:rerun-if-env-changed=CARGO_BUILD_JOBS");
    println!("cargo:rerun-if-env-changed=CARGO_HOME");
    println!("cargo:rerun-if-env-changed=CARGO_PROFILE_DEV_DEBUG");
    println!("cargo:rerun-if-env-changed=CARGO_TARGET_DIR");
    println!("cargo:rerun-if-env-changed=HOME");
    println!("cargo:rerun-if-env-changed=RUSTC");
    println!("cargo:rerun-if-env-changed=USERPROFILE");

    let rust_sysroot = rust_sysroot();
    retain_rust_tool(
        "CARGO",
        "cargo",
        &rust_sysroot,
        "ACACIA_ACCEPTANCE_RETAINED_CARGO_PATH",
        "ACACIA_ACCEPTANCE_RETAINED_CARGO",
    );
    retain_rust_tool(
        "RUSTC",
        "rustc",
        &rust_sysroot,
        "ACACIA_ACCEPTANCE_RETAINED_RUSTC_PATH",
        "ACACIA_ACCEPTANCE_RETAINED_RUSTC",
    );
    retain_cargo_home();
    retain_cargo_target_root();
    retain_cargo_build_jobs();
    retain_cargo_profile_dev_debug();

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_environment = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    match (target_os.as_str(), target_environment.as_str()) {
        // `-tests` only reaches integration tests, not the `--lib` test binary the dev
        // runner builds as the acceptance worker, so these stay unqualified.
        ("linux", _) => {
            println!("cargo:rustc-link-arg=-Wl,--export-dynamic");
        }
        ("windows", "gnu") => {
            println!("cargo:rustc-link-arg=-Wl,--export-all-symbols");
        }
        ("windows", "msvc") => {
            println!("cargo:rustc-link-arg=/EXPORT:acacia_ffi_main_program_marker");
        }
        _ => {}
    }
}

fn retain_cargo_home() {
    let source = std::env::var_os("CARGO_HOME")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(default_cargo_home);
    let retained = absolute_build_path(source, "Cargo home");
    emit_retained_path("ACACIA_ACCEPTANCE_RETAINED_CARGO_HOME", &retained);
}

fn default_cargo_home() -> std::path::PathBuf {
    #[cfg(windows)]
    let user_home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"));
    #[cfg(not(windows))]
    let user_home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    let user_home = user_home.unwrap_or_else(|| {
        panic!("derive Cargo home: neither CARGO_HOME, HOME, nor USERPROFILE is set")
    });
    std::path::PathBuf::from(user_home).join(".cargo")
}

fn retain_cargo_target_root() {
    let Some(source) = std::env::var_os("CARGO_TARGET_DIR") else {
        return;
    };
    let retained = canonical_build_directory(source.into(), "Cargo target root");
    emit_retained_path("ACACIA_ACCEPTANCE_RETAINED_CARGO_TARGET_ROOT", &retained);
}

fn retain_cargo_build_jobs() {
    let jobs = match std::env::var("CARGO_BUILD_JOBS") {
        Ok(jobs) => jobs,
        Err(std::env::VarError::NotPresent) => std::thread::available_parallelism()
            .map(std::num::NonZeroUsize::get)
            .unwrap_or(1)
            .to_string(),
        Err(std::env::VarError::NotUnicode(_)) => {
            panic!("build-time CARGO_BUILD_JOBS is not valid UTF-8")
        }
    };
    let parsed = jobs.parse::<usize>().unwrap_or_else(|error| {
        panic!("build-time CARGO_BUILD_JOBS `{jobs}` is not a positive integer: {error}")
    });
    assert!(parsed > 0, "build-time CARGO_BUILD_JOBS must be positive");
    println!("cargo:rustc-env=ACACIA_ACCEPTANCE_RETAINED_CARGO_BUILD_JOBS={parsed}");
}

fn retain_cargo_profile_dev_debug() {
    let value = match std::env::var("CARGO_PROFILE_DEV_DEBUG") {
        Ok(value) => value,
        Err(std::env::VarError::NotPresent) => return,
        Err(std::env::VarError::NotUnicode(_)) => {
            panic!("build-time CARGO_PROFILE_DEV_DEBUG is not valid UTF-8")
        }
    };
    assert!(
        !value.is_empty()
            && !value
                .chars()
                .any(|character| matches!(character, '\0' | '\r' | '\n')),
        "build-time CARGO_PROFILE_DEV_DEBUG is empty or contains a control delimiter"
    );
    println!("cargo:rustc-env=ACACIA_ACCEPTANCE_RETAINED_CARGO_PROFILE_DEV_DEBUG={value}");
}

fn canonical_build_directory(source: std::path::PathBuf, label: &str) -> std::path::PathBuf {
    let retained = std::fs::canonicalize(&source)
        .unwrap_or_else(|error| panic!("canonicalize retained {label} {source:?}: {error}"));
    let metadata = retained
        .symlink_metadata()
        .unwrap_or_else(|error| panic!("inspect retained {label} {retained:?}: {error}"));
    assert!(
        metadata.file_type().is_dir(),
        "retained {label} {retained:?} is not a real directory"
    );
    retained
}

fn absolute_build_path(source: std::path::PathBuf, label: &str) -> std::path::PathBuf {
    if source.is_absolute() {
        return source;
    }
    std::env::current_dir()
        .unwrap_or_else(|error| panic!("resolve retained {label} from {source:?}: {error}"))
        .join(source)
}

fn emit_retained_path(retained_variable: &str, retained: &std::path::Path) {
    let retained = retained
        .to_str()
        .unwrap_or_else(|| panic!("retained path {retained:?} is not valid UTF-8"));
    println!("cargo:rustc-env={retained_variable}={retained}");
}

fn rust_sysroot() -> std::path::PathBuf {
    let rustc = std::env::var_os("RUSTC")
        .unwrap_or_else(|| panic!("Cargo did not provide RUSTC to acacia-acceptance/build.rs"));
    let output = std::process::Command::new(&rustc)
        .args(["--print", "sysroot"])
        .output()
        .unwrap_or_else(|error| panic!("query retained Rust sysroot with {rustc:?}: {error}"));
    assert!(
        output.status.success(),
        "query retained Rust sysroot with {rustc:?} failed with {}: {}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = std::str::from_utf8(&output.stdout)
        .unwrap_or_else(|error| panic!("retained Rust sysroot output is not UTF-8: {error}"));
    let sysroot = stdout.trim();
    assert!(!sysroot.is_empty(), "retained Rust sysroot is empty");
    std::fs::canonicalize(sysroot)
        .unwrap_or_else(|error| panic!("canonicalize retained Rust sysroot {sysroot:?}: {error}"))
}

fn retain_rust_tool(
    source_variable: &str,
    tool_name: &str,
    rust_sysroot: &std::path::Path,
    retained_variable: &str,
    retained_identity_prefix: &str,
) {
    let expected_name = format!("{tool_name}{}", std::env::consts::EXE_SUFFIX);
    let source = std::env::var_os(source_variable).unwrap_or_else(|| {
        panic!("Cargo did not provide {source_variable} to acacia-acceptance/build.rs")
    });
    let source = std::path::PathBuf::from(source);
    let direct = std::fs::canonicalize(&source).ok().filter(|path| {
        path.file_name().and_then(|name| name.to_str()) == Some(expected_name.as_str())
    });
    let retained = direct.unwrap_or_else(|| {
        let candidate = rust_sysroot.join("bin").join(&expected_name);
        std::fs::canonicalize(&candidate).unwrap_or_else(|error| {
            panic!(
                "resolve retained {tool_name} from {source_variable}={source:?} or Rust sysroot \
                 candidate {candidate:?}: {error}"
            )
        })
    });
    assert_eq!(
        retained.file_name().and_then(|name| name.to_str()),
        Some(expected_name.as_str()),
        "retained {tool_name} path {retained:?} has the wrong executable name"
    );
    emit_retained_path(retained_variable, &retained);
    emit_retained_executable_identity(tool_name, &retained, retained_identity_prefix);
}

fn emit_retained_executable_identity(
    tool_name: &str,
    retained: &std::path::Path,
    retained_identity_prefix: &str,
) {
    println!("cargo:rerun-if-changed={}", retained.display());
    let mut file = std::fs::File::open(retained)
        .unwrap_or_else(|error| panic!("open retained {tool_name} {retained:?}: {error}"));
    let metadata = file
        .metadata()
        .unwrap_or_else(|error| panic!("inspect retained {tool_name} {retained:?}: {error}"));
    assert!(
        metadata.is_file(),
        "retained {tool_name} {retained:?} is not a regular file"
    );
    assert!(
        metadata.len() > 0,
        "retained {tool_name} {retained:?} is empty"
    );
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    let mut byte_length = 0_u64;
    loop {
        let read = file
            .read(&mut buffer)
            .unwrap_or_else(|error| panic!("read retained {tool_name} {retained:?}: {error}"));
        if read == 0 {
            break;
        }
        byte_length = byte_length
            .checked_add(read as u64)
            .unwrap_or_else(|| panic!("retained {tool_name} {retained:?} is too large"));
        hasher.update(&buffer[..read]);
    }
    assert_eq!(
        byte_length,
        metadata.len(),
        "retained {tool_name} {retained:?} changed while its build identity was captured"
    );
    let digest = hasher
        .finalize()
        .iter()
        .fold(String::with_capacity(64), |mut output, byte| {
            write!(&mut output, "{byte:02x}").expect("writing to a String cannot fail");
            output
        });
    println!("cargo:rustc-env={retained_identity_prefix}_BYTE_LENGTH={byte_length}");
    println!("cargo:rustc-env={retained_identity_prefix}_SHA256={digest}");
}
