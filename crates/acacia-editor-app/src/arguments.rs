use std::{ffi::OsString, path::PathBuf};

const SERVE: &str = "--serve";
const SERVE_AT: &str = "--serve=";

#[derive(Default)]
pub struct EditorArguments {
    pub project: Option<OsString>,
    pub serve: Option<ControlSocket>,
}

/// Where `--serve` asked the live control endpoint to listen.
#[derive(Debug, PartialEq, Eq)]
pub enum ControlSocket {
    /// Bare `--serve`: the socket named after the project the editor started
    /// on, in the user's private runtime directory, where a driver finds it.
    Default,
    /// `--serve=<path>`.
    At(PathBuf),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EditorArgsError {
    ServeUnsupportedPlatform,
    DuplicateServe,
    ServePathNonUtf8,
    ServePathEmpty,
    UnknownArgument(String),
    MultipleProjectPaths,
}

impl std::fmt::Display for EditorArgsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ServeUnsupportedPlatform => {
                f.write_str("--serve requires Unix-domain sockets, which are unavailable on this platform")
            }
            Self::DuplicateServe => f.write_str("--serve may only be specified once"),
            Self::ServePathNonUtf8 => f.write_str("--serve=<path> needs a UTF-8 socket path"),
            Self::ServePathEmpty => f.write_str("--serve=<path> needs a socket path"),
            Self::UnknownArgument(arg) => write!(f, "unknown editor argument: {arg}"),
            Self::MultipleProjectPaths => f.write_str("the editor accepts one project path"),
        }
    }
}

impl std::error::Error for EditorArgsError {}

impl EditorArguments {
    pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Self, EditorArgsError> {
        let mut parsed = Self::default();
        let mut positional = false;
        for arg in args {
            if !positional && arg == "--" {
                positional = true;
                continue;
            }
            if !positional && let Some(socket) = control_socket(&arg)? {
                if !cfg!(unix) {
                    return Err(EditorArgsError::ServeUnsupportedPlatform);
                }
                if parsed.serve.replace(socket).is_some() {
                    return Err(EditorArgsError::DuplicateServe);
                }
                continue;
            }
            if !positional && arg.to_string_lossy().starts_with('-') {
                return Err(EditorArgsError::UnknownArgument(arg.to_string_lossy().into_owned()));
            }
            if parsed.project.replace(arg).is_some() {
                return Err(EditorArgsError::MultipleProjectPaths);
            }
        }
        Ok(parsed)
    }
}

/// The endpoint `arg` asks for, when it is `--serve` or `--serve=<path>`.
fn control_socket(arg: &OsString) -> Result<Option<ControlSocket>, EditorArgsError> {
    if arg == SERVE {
        return Ok(Some(ControlSocket::Default));
    }
    if !arg.as_encoded_bytes().starts_with(SERVE_AT.as_bytes()) {
        return Ok(None);
    }
    let path = arg
        .to_str()
        .ok_or(EditorArgsError::ServePathNonUtf8)?
        .strip_prefix(SERVE_AT)
        .filter(|path| !path.is_empty())
        .ok_or(EditorArgsError::ServePathEmpty)?;
    Ok(Some(ControlSocket::At(path.into())))
}

#[cfg(test)]
#[path = "tests/arguments/mod.rs"]
mod tests;
