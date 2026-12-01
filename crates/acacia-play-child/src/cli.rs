//! The child's command line: one option wide, and the same in every image.
//!
//! Reading the command line is separate from acting on it, because the child's
//! two halves are compiled separately: an image built without the play backend
//! reads the very same command line, it just has no session to open.

use std::ffi::OsString;
use std::fmt;
use std::path::PathBuf;

/// The one option the child understands.
pub const EMIT_SCRIPT_MANIFESTS: &str = "--emit-script-manifests";
/// Export the editor extensions linked into this image.
pub const EMIT_EDITOR_DECLARATIONS: &str = "--emit-editor-declarations";
pub const PROJECT_TESTS: &str = "--project-tests";
/// Path for merged Chrome/Perfetto process trace output.
pub const TRACE_OUT: &str = "--trace-out";

/// What a command line asked the child to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Serve play mode over stdin and stdout. The no-argument default, and the
    /// only thing the editor's IPC backend ever asks for.
    Serve,
    ProjectTests,
    /// Write this image's script manifests to the given path, then exit.
    EmitScriptManifests(PathBuf),
    /// Write this image's editor declarations, then exit.
    EmitEditorDeclarations(PathBuf),
}

/// A command line the child cannot act on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArgError {
    /// [`EMIT_SCRIPT_MANIFESTS`] without the path it writes.
    MissingPath,
    /// An argument the child does not understand, or one too many.
    Unexpected(OsString),
}

impl Command {
    /// Read a command line whose program name has already been dropped.
    ///
    /// Anything beyond the one option is rejected rather than ignored: the
    /// child is spawned by other programs, and a host that passes something
    /// this build does not know must learn that from the exit code rather than
    /// from a session that quietly did something else.
    pub fn parse<I>(args: I) -> Result<Self, ArgError>
    where
        I: IntoIterator,
        I::Item: Into<OsString>,
    {
        let mut args = args.into_iter().map(|argument| -> OsString { argument.into() });
        let Some(first) = args.next() else {
            return Ok(Self::Serve);
        };
        if first == PROJECT_TESTS {
            return match args.next() {
                None => Ok(Self::ProjectTests),
                Some(extra) => Err(ArgError::Unexpected(extra)),
            };
        }
        if first != EMIT_SCRIPT_MANIFESTS && first != EMIT_EDITOR_DECLARATIONS {
            return Err(ArgError::Unexpected(first));
        }
        let Some(path) = args.next() else {
            return Err(ArgError::MissingPath);
        };
        match args.next() {
            Some(extra) => Err(ArgError::Unexpected(extra)),
            None if first == EMIT_SCRIPT_MANIFESTS => Ok(Self::EmitScriptManifests(PathBuf::from(path))),
            None => Ok(Self::EmitEditorDeclarations(PathBuf::from(path))),
        }
    }

    /// Parse the child command line alongside an optional global `--trace-out <path>`.
    pub fn parse_with_trace<I>(args: I) -> Result<(Self, Option<PathBuf>), ArgError>
    where
        I: IntoIterator,
        I::Item: Into<OsString>,
    {
        let mut iter = args.into_iter().map(Into::into);
        let mut remaining = Vec::new();
        let mut trace_out = None;
        while let Some(arg) = iter.next() {
            if arg == TRACE_OUT {
                let path = iter.next().ok_or(ArgError::MissingPath)?;
                trace_out = Some(PathBuf::from(path));
                continue;
            }
            if let Some(raw) = arg.to_str().and_then(|s| s.strip_prefix("--trace-out=")) {
                trace_out = Some(PathBuf::from(raw));
                continue;
            }
            remaining.push(arg);
        }
        Ok((Self::parse(remaining)?, trace_out))
    }
}

impl fmt::Display for ArgError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingPath => write!(
                f,
                "{EMIT_SCRIPT_MANIFESTS} and {EMIT_EDITOR_DECLARATIONS} need the path of the document to write"
            ),
            Self::Unexpected(argument) => write!(
                f,
                "unexpected argument {argument:?}: the child takes either no arguments, \
                 to serve play mode, or {EMIT_SCRIPT_MANIFESTS} <path> or {EMIT_EDITOR_DECLARATIONS} <path> or {PROJECT_TESTS}"
            ),
        }
    }
}

impl std::error::Error for ArgError {}
