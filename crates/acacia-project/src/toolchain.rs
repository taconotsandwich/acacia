use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const PROCESS_LOCAL_STARTUP_ENVIRONMENT: [&str; 1] = ["ACACIA_EDITOR_WORLD_FILE"];

/// Build the canonical child `Command` for launching the Acacia editor against
/// `project_path`: strips process-local startup environment variables so a
/// child window does not collide on live sockets or test startup flags, and
/// ensures Rustup's `cargo` is on `PATH` when launched from a desktop bundle.
pub fn editor_process_command(executable: &Path, project_path: &Path) -> Command {
    let mut command = Command::new(executable);
    command.env("ACACIA_EDITOR_PROJECT", project_path);
    for key in PROCESS_LOCAL_STARTUP_ENVIRONMENT {
        command.env_remove(key);
    }
    if let Some(path) = acacia_engine_identity::toolchain::path_with_cargo(
        std::env::var_os("PATH").as_deref(),
        std::env::var_os("CARGO_HOME").as_deref(),
        std::env::home_dir().as_deref(),
    ) {
        command.env("PATH", path);
    }
    command
}

#[derive(Debug, thiserror::Error)]
pub enum ToolchainError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("audio_asio CLANG_PATH={} does not name a compiler executable", path.display())]
    InvalidClangPath { path: PathBuf },
    #[error(
        "audio_asio cannot find clang beside {}; set CLANG_PATH to the clang executable from that LLVM installation",
        library_dir.display()
    )]
    MissingClangBesideLibclang { library_dir: PathBuf },
    #[error(
        "audio_asio could not locate Windows headers through {}; install the complete MinGW-w64 toolchain",
        compiler.display()
    )]
    MissingMinGwWindowsHeaders { compiler: PathBuf },
    #[error("audio_asio Windows header path must be UTF-8 for bindgen")]
    NonUtf8WindowsHeaderPath { path: PathBuf },
    #[error(
        "audio_asio requires the ASIO SDK. Set CPAL_ASIO_DIR to its root directory; {} is missing {}",
        path.display(),
        missing.join(", ")
    )]
    MissingAsioSdk { path: PathBuf, missing: Vec<&'static str> },
    #[error(
        "audio_asio cannot find libclang at LIBCLANG_PATH={}; set it to the LLVM directory containing libclang",
        path.display()
    )]
    InvalidLibclangPath { path: PathBuf },
    #[error(
        "audio_asio requires LLVM/libclang. Install LLVM and set LIBCLANG_PATH to its library directory \
         (LLVM/bin on Windows)."
    )]
    MissingLibclang,
    #[error(
        "Windows cross-build requires the MinGW-w64 toolchain: `{name}` was not found on PATH or in the common \
         Homebrew bin directories. Install it with `brew install mingw-w64`."
    )]
    MissingMinGwTool { name: String },
}

const SDK_FILES: &[&str] = &[
    "common/asio.h",
    "common/asiosys.h",
    "common/asio.cpp",
    "host/asiodrivers.h",
    "host/asiodrivers.cpp",
    "host/pc/asiolist.h",
    "host/pc/asiolist.cpp",
];

pub fn configure_asio(command: &mut Command, target: &str) -> Result<(), ToolchainError> {
    let sdk = std::env::var_os("CPAL_ASIO_DIR").map(PathBuf::from);
    let sdk = sdk_directory(sdk.as_deref(), &std::env::temp_dir().join("asio_sdk"))?;
    let clang = std::env::var_os("LIBCLANG_PATH").map(PathBuf::from);
    let clang = libclang_directory(clang.as_deref(), &libclang_candidates())?;
    let executable = std::env::var_os("CLANG_PATH").map(PathBuf::from);
    let executable = clang_executable(executable.as_deref(), &clang)?;
    // Keep paths absolute: dependency build scripts run from their own crates.
    command.env("CPAL_ASIO_DIR", sdk);
    command.env("LIBCLANG_PATH", clang);
    command.env("CLANG_PATH", executable);
    if target.ends_with("-windows-gnu") {
        configure_mingw_headers(command, target)?;
    }
    Ok(())
}

fn clang_executable(explicit: Option<&Path>, library: &Path) -> Result<PathBuf, ToolchainError> {
    if let Some(path) = explicit {
        return path
            .is_file()
            .then(|| path.canonicalize().ok())
            .flatten()
            .ok_or_else(|| ToolchainError::InvalidClangPath {
                path: path.to_path_buf(),
            });
    }
    // Bindgen probes the clang executable for built-in header paths. Mixing
    // Xcode's clang with a Homebrew libclang can produce incompatible intrinsics.
    let directories = [library.to_path_buf(), library.join("../bin")];
    acacia_fs::find_executable_in("clang", directories.iter().map(PathBuf::as_path))
        .and_then(|path| path.canonicalize().ok())
        .ok_or_else(|| ToolchainError::MissingClangBesideLibclang {
            library_dir: library.to_path_buf(),
        })
}

fn configure_mingw_headers(command: &mut Command, target: &str) -> Result<(), ToolchainError> {
    let compiler = resolve_mingw_tool("x86_64-w64-mingw32-g++")?;
    let output = Command::new(&compiler)
        .args(["-E", "-x", "c++", "-", "-v"])
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output()?;
    let headers = output
        .status
        .success()
        .then(|| windows_headers(&String::from_utf8_lossy(&output.stderr)))
        .flatten()
        .ok_or(ToolchainError::MissingMinGwWindowsHeaders { compiler })?;
    let key = format!("BINDGEN_EXTRA_CLANG_ARGS_{target}");
    let inherited = std::env::var(&key)
        .or_else(|_| std::env::var(format!("BINDGEN_EXTRA_CLANG_ARGS_{}", target.replace('-', "_"))))
        .or_else(|_| std::env::var("BINDGEN_EXTRA_CLANG_ARGS"))
        .unwrap_or_default();
    command.env(key, include_args(&inherited, &headers)?);
    Ok(())
}

fn windows_headers(search: &str) -> Option<PathBuf> {
    search
        .lines()
        .skip_while(|line| line.trim() != "#include <...> search starts here:")
        .skip(1)
        .take_while(|line| line.trim() != "End of search list.")
        .map(|line| PathBuf::from(line.trim()))
        .find(|path| path.join("windows.h").is_file())?
        .canonicalize()
        .ok()
}

fn include_args(inherited: &str, path: &Path) -> Result<String, ToolchainError> {
    let path = path.to_str().ok_or_else(|| ToolchainError::NonUtf8WindowsHeaderPath {
        path: path.to_path_buf(),
    })?;
    // Bindgen tokenizes this value as shell words; no shell executes it.
    let quoted = path.replace('\\', "\\\\").replace('"', "\\\"");
    Ok(format!("{inherited} -isystem \"{quoted}\""))
}

fn sdk_directory(explicit: Option<&Path>, cached: &Path) -> Result<PathBuf, ToolchainError> {
    let path = explicit.unwrap_or(cached);
    let missing: Vec<_> = SDK_FILES
        .iter()
        .copied()
        .filter(|file| !path.join(file).is_file())
        .collect();
    if !missing.is_empty() {
        return Err(ToolchainError::MissingAsioSdk {
            path: path.to_path_buf(),
            missing,
        });
    }
    Ok(path.canonicalize()?)
}

fn libclang_directory(explicit: Option<&Path>, candidates: &[PathBuf]) -> Result<PathBuf, ToolchainError> {
    if let Some(path) = explicit {
        return library_directory(path).ok_or_else(|| ToolchainError::InvalidLibclangPath {
            path: path.to_path_buf(),
        });
    }
    candidates
        .iter()
        .find_map(|path| library_directory(path))
        .ok_or(ToolchainError::MissingLibclang)
}

fn library_directory(path: &Path) -> Option<PathBuf> {
    let matches = |path: &Path| {
        path.is_file()
            && path.file_name().and_then(|name| name.to_str()).is_some_and(|name| {
                matches!(name, "libclang.dll" | "clang.dll" | "libclang.dylib" | "libclang.so")
                    || name.starts_with("libclang.so.")
                    || name
                        .strip_prefix("libclang-")
                        .and_then(|version| version.strip_suffix(".so"))
                        .is_some_and(|version| {
                            !version.is_empty() && version.chars().all(|c| c.is_ascii_digit() || c == '.')
                        })
            })
    };
    if matches(path) {
        return path.parent()?.canonicalize().ok();
    }
    std::fs::read_dir(path)
        .ok()?
        .flatten()
        .any(|entry| matches(&entry.path()))
        .then(|| path.canonicalize().ok())
        .flatten()
}

fn libclang_candidates() -> Vec<PathBuf> {
    let mut paths: Vec<_> = std::env::var_os("PATH")
        .map(|value| std::env::split_paths(&value).collect())
        .unwrap_or_default();
    let llvm = std::env::var_os("LLVM_CONFIG_PATH")
        .map(PathBuf::from)
        .or_else(|| acacia_fs::find_executable_in("llvm-config", paths.iter().map(PathBuf::as_path)));
    if let Some(output) = llvm.and_then(|llvm| Command::new(llvm).arg("--libdir").output().ok())
        && output.status.success()
    {
        let path = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        if !path.is_empty() {
            paths.insert(0, PathBuf::from(path));
        }
    }
    for key in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(root) = std::env::var_os(key) {
            paths.push(PathBuf::from(root).join("LLVM/bin"));
        }
    }
    for path in [
        "/opt/homebrew/opt/llvm/lib",
        "/usr/local/opt/llvm/lib",
        "/Applications/Xcode.app/Contents/Developer/Toolchains/XcodeDefault.xctoolchain/usr/lib",
        "/usr/lib",
        "/usr/lib64",
        "/usr/lib/x86_64-linux-gnu",
        "/usr/lib/aarch64-linux-gnu",
    ] {
        paths.push(PathBuf::from(path));
    }
    paths
}

/// Resolve the same MinGW toolchain for cross-linking and runtime DLL staging.
/// The executable lookup handles PATHEXT on Windows.
pub fn resolve_mingw_tool(name: &str) -> Result<PathBuf, ToolchainError> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).collect())
        .unwrap_or_default();
    for extra in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"] {
        dirs.push(PathBuf::from(extra));
    }
    acacia_fs::find_executable_in(name, dirs).ok_or_else(|| ToolchainError::MissingMinGwTool { name: name.to_owned() })
}

#[cfg(test)]
#[path = "tests/toolchain.rs"]
mod tests;
