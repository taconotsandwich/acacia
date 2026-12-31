use std::path::{Path, PathBuf};
use std::process::Command;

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
    #[error(
        "Windows cross-build requires the MinGW-w64 toolchain: `{name}` was not found on PATH or in the common \
         Homebrew bin directories. Install it with `brew install mingw-w64`."
    )]
    MissingMinGwTool { name: String },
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
    find_mingw_tool(name, &dirs, cfg!(windows))
        .ok_or_else(|| ToolchainError::MissingMinGwTool { name: name.to_owned() })
}

const MINGW_PREFIX: &str = "x86_64-w64-mingw32-";

/// A MinGW-w64 for Windows itself names its compilers with the target prefix
/// but its archiver and object tools without it, so on a Windows host the
/// plain name counts in a directory that holds the prefixed compiler. On any
/// other host a plain name there is the host's own tool.
fn find_mingw_tool(name: &str, dirs: &[PathBuf], windows_host: bool) -> Option<PathBuf> {
    let find = |name: &str, dir: &Path| acacia_fs::find_executable_in(name, [dir]);
    dirs.iter().find_map(|dir| find(name, dir)).or_else(|| {
        let plain = name.strip_prefix(MINGW_PREFIX).filter(|_| windows_host)?;
        dirs.iter()
            .filter(|dir| find(&format!("{MINGW_PREFIX}gcc"), dir).is_some())
            .find_map(|dir| find(plain, dir))
    })
}

#[cfg(test)]
#[path = "tests/toolchain/mod.rs"]
mod tests;
